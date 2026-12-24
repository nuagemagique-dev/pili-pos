package dev.nuagemagique.pilipos.handheld

import android.content.Context
import androidx.lifecycle.ViewModelStore
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.settings.admin
import dev.nuagemagique.pilipos.feature.settings.cashier
import dev.nuagemagique.pilipos.ui.state.EFT_APPROVED
import dev.nuagemagique.pilipos.ui.state.eftPayment
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.HandheldPayment
import uniffi.pos_ffi.HandheldPaymentState
import uniffi.pos_ffi.HandheldStatus
import uniffi.pos_ffi.ManualCardKind
import uniffi.pos_ffi.ManualEftOutcome
import uniffi.pos_ffi.PairingView
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.User

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class HandheldViewModelTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() = Dispatchers.resetMain()

    private suspend fun TestScope.rig(
        status: HandheldStatus = handheldStatus(),
        who: User? = admin,
    ): HandheldRig = handheldRig(tmp.root, context, who, status)

    /** A rig whose code for "Terrasse 2" is on screen, valid 5 minutes. */
    private suspend fun TestScope.showing(): HandheldRig {
        val r = rig()
        coEvery { r.admin.beginPairing(any()) } returns PairingView("pili:1", "2026-12-24T18:47:00Z", "Terrasse 2")
        r.model.startPairing()
        r.model.confirmName(" Terrasse 2 ")
        runCurrent()
        return r
    }

    /** Lets [seconds] pass on both clocks. */
    private fun TestScope.pass(
        r: HandheldRig,
        seconds: Int,
    ) = repeat(seconds) {
        r.now = r.now.plusSeconds(1)
        advanceTimeBy(HANDHELD_TICK_MS)
        runCurrent()
    }

    @Test
    fun aManagerSeesTheStatus() =
        runTest {
            val r = rig()
            assertTrue(r.state.manager)
            assertEquals(handheldStatus(), r.state.status)
            assertTrue(r.state.canPair)
        }

    @Test
    fun anyoneElseAsksTheEngineNothing() =
        runTest {
            val r = rig(who = cashier)
            r.model.startPolling()
            pass(r, 30)
            r.model.stopPolling()
            assertFalse(r.state.manager)
            assertNull(r.state.status)
            coVerify(exactly = 0) { r.admin.status() }
        }

    @Test
    fun aFailedFirstReadIsShownAndTriedAgain() =
        runTest {
            val r = rig(who = null)
            coEvery { r.admin.status() } throws PosException.Coded("forbidden", emptyMap())
            with(r.env) { loginAs(admin) }
            assertEquals(r.env.text("err_forbidden"), r.state.loadError)
            coEvery { r.admin.status() } returns handheldStatus()
            r.model.retry()
            runCurrent()
            assertNull(r.state.loadError)
            assertNotNull(r.state.status)
        }

    @Test
    fun aMissedReadKeepsTheLastStatus() =
        runTest {
            val r = rig()
            coEvery { r.admin.status() } throws PosException.Internal("busy")
            r.model.startPolling()
            pass(r, HANDHELD_POLL_TICKS)
            r.model.stopPolling()
            coVerify(exactly = 2) { r.admin.status() }
            assertEquals(handheldStatus(), r.state.status)
            assertNull(r.state.loadError)
        }

    @Test
    fun switchingOnActsAtOnce() =
        runTest {
            val r = rig(handheldStatus(enabled = false))
            coEvery { r.admin.setEnabled(true) } returns handheldStatus()
            assertFalse(r.state.canPair)
            r.model.toggle()
            runCurrent()
            assertEquals(true, r.state.status?.enabled)
            assertFalse(r.state.busy)
        }

    @Test
    fun switchingOffAsksFirst() =
        runTest {
            val r = rig()
            coEvery { r.admin.setEnabled(false) } returns handheldStatus(enabled = false)
            r.model.toggle()
            assertEquals(HandheldQuestion.SwitchOff, r.state.question)
            r.model.answer(false)
            runCurrent()
            assertNull(r.state.question)
            coVerify(exactly = 0) { r.admin.setEnabled(any()) }
            r.model.toggle()
            r.model.answer(true)
            runCurrent()
            assertEquals(false, r.state.status?.enabled)
        }

    @Test
    fun aRefusedSwitchOffSaysWhyWhateverTheKindOfTheRefusal() =
        runTest {
            val r = rig()
            val refusals =
                mapOf(
                    PosException.Coded("handheld_payment_open", emptyMap()) to R.string.hht_off_refused_payment,
                    PosException.Internal("handheld_sign_pending") to R.string.hht_off_refused_fdm,
                )
            for ((refusal, text) in refusals) {
                coEvery { r.admin.setEnabled(false) } throws refusal
                r.model.toggle()
                r.model.answer(true)
                runCurrent()
                assertEquals(r.text(text), r.state.refusalOf(HandheldPanel.Switch))
                assertNull(r.state.refusalOf(HandheldPanel.Devices))
                assertEquals(true, r.state.status?.enabled)
            }
        }

    @Test
    fun aSecondTapWaitsForTheFirst() =
        runTest {
            val r = rig(handheldStatus(enabled = false))
            val answer = CompletableDeferred<HandheldStatus>()
            coEvery { r.admin.setEnabled(true) } coAnswers { answer.await() }
            r.model.toggle()
            r.model.toggle()
            r.model.pickProvider(PROVIDER_WORLDLINE)
            runCurrent()
            assertTrue(r.state.busy)
            answer.complete(handheldStatus())
            runCurrent()
            coVerify(exactly = 1) { r.admin.setEnabled(true) }
            assertFalse(r.state.worldlineProposed)
        }

    @Test
    fun worldlineIsStoredOnlyOnceTheTrialIsAccepted() =
        runTest {
            val r = rig()
            coEvery { r.admin.setProvider(PROVIDER_WORLDLINE, true) } returns handheldStatus(provider = PROVIDER_WORLDLINE, accepted = true)
            r.model.pickProvider(PROVIDER_WORLDLINE)
            runCurrent()
            assertEquals(PROVIDER_WORLDLINE, r.state.provider)
            assertTrue(r.state.mustAccept)
            coVerify(exactly = 0) { r.admin.setProvider(any(), any()) }
            r.model.acceptTrial()
            runCurrent()
            assertFalse(r.state.mustAccept)
            assertEquals(PROVIDER_WORLDLINE, r.state.status?.provider)
        }

    @Test
    fun pickingWorldlineStopsTheFormerProviderAtOnce() =
        runTest {
            val r = rig(handheldStatus(provider = PROVIDER_SIMULATOR, simulator = true))
            coEvery { r.admin.setProvider(PROVIDER_NONE, false) } returns handheldStatus(simulator = true)
            r.model.pickProvider(PROVIDER_WORLDLINE)
            runCurrent()
            assertEquals(PROVIDER_NONE, r.state.status?.provider)
            assertTrue(r.state.mustAccept)
        }

    @Test
    fun leavingWorldlineClearsTheAcceptance() =
        runTest {
            val r = rig(handheldStatus(provider = PROVIDER_WORLDLINE, accepted = true))
            coEvery { r.admin.setProvider(PROVIDER_NONE, false) } returns handheldStatus()
            r.model.pickProvider(PROVIDER_NONE)
            runCurrent()
            assertEquals(PROVIDER_NONE, r.state.provider)
            r.model.pickProvider(PROVIDER_WORLDLINE)
            assertTrue(r.state.mustAccept)
        }

    @Test
    fun aRefusedProviderIsExplained() =
        runTest {
            val r = rig(handheldStatus(simulator = true))
            coEvery { r.admin.setProvider(any(), any()) } throws PosException.Coded("handheld_provider_invalid", emptyMap())
            r.model.pickProvider(PROVIDER_SIMULATOR)
            runCurrent()
            assertEquals(r.text(R.string.hht_err_handheld_provider_invalid), r.state.refusalOf(HandheldPanel.Provider))
            assertEquals(PROVIDER_NONE, r.state.provider)
        }

    @Test
    fun theCodeShowsItsCountdownThenExpires() =
        runTest {
            val r = showing()
            coVerify { r.admin.beginPairing("Terrasse 2") }
            val shown = r.state.pairing as HandheldPairing.Showing
            assertEquals(300L, shown.secondsLeft)
            assertEquals(modules(), shown.matrix)
            r.model.startPolling()
            pass(r, 299)
            assertEquals(1L, (r.state.pairing as HandheldPairing.Showing).secondsLeft)
            pass(r, 1)
            val expired = r.state.pairing as HandheldPairing.Showing
            assertTrue(expired.expired)
            assertNull(expired.matrix)
            coEvery { r.admin.beginPairing(any()) } returns PairingView("pili:2", "2026-12-24T18:52:00Z", "Terrasse 2")
            r.model.newCode()
            runCurrent()
            r.model.stopPolling()
            assertEquals(300L, (r.state.pairing as HandheldPairing.Showing).secondsLeft)
            coVerify(exactly = 0) { r.admin.cancelPairing() }
        }

    @Test
    fun aNewHandheldClosesTheCodeWithinTwoSeconds() =
        runTest {
            val r = showing()
            r.model.startPolling()
            pass(r, 2)
            assertTrue(r.state.pairing is HandheldPairing.Showing)
            coEvery { r.admin.status() } returns handheldStatus(devices = listOf(device(3, "Terrasse 2"), device(1)))
            pass(r, HANDHELD_PAIRING_POLL_TICKS)
            r.model.stopPolling()
            assertNull(r.state.pairing)
            assertEquals("Terrasse 2", r.state.linked)
            r.model.cancelPairing()
            runCurrent()
            coVerify(exactly = 0) { r.admin.cancelPairing() }
        }

    @Test
    fun cancellingVoidsTheCode() =
        runTest {
            val r = showing()
            r.model.cancelPairing()
            runCurrent()
            assertNull(r.state.pairing)
            coVerify(exactly = 1) { r.admin.cancelPairing() }
        }

    @Test
    fun cancellingWhileTheCodeIsMadeVoidsItToo() =
        runTest {
            val r = rig()
            val made = CompletableDeferred<PairingView>()
            coEvery { r.admin.beginPairing(any()) } coAnswers { made.await() }
            r.model.startPairing()
            r.model.confirmName("Bar")
            runCurrent()
            assertEquals(HandheldPairing.Preparing("Bar"), r.state.pairing)
            r.model.cancelPairing()
            made.complete(PairingView("pili:1", "2026-12-24T18:47:00Z", "Bar"))
            runCurrent()
            assertNull(r.state.pairing)
            coVerify(exactly = 1) { r.admin.cancelPairing() }
        }

    @Test
    fun leavingThePageVoidsTheCode() =
        runTest {
            val r = showing()
            val store = ViewModelStore()
            store.put("handheld", r.model)
            store.clear()
            runCurrent()
            coVerify(exactly = 1) { r.admin.cancelPairing() }
        }

    @Test
    fun aRefusedNameIsExplainedAndNothingIsShown() =
        runTest {
            val r = rig()
            coEvery { r.admin.beginPairing(any()) } throws PosException.Coded("handheld_name_invalid", emptyMap())
            r.model.startPairing()
            r.model.confirmName("")
            runCurrent()
            assertNull(r.state.pairing)
            assertEquals(r.text(R.string.hht_err_handheld_name_invalid), r.state.refusalOf(HandheldPanel.Devices))
        }

    @Test
    fun noSixthHandheld() =
        runTest {
            val r = rig(handheldStatus(devices = (1L..5L).map { device(it) } + device(6, revoked = true)))
            assertTrue(r.state.full)
            r.model.startPairing()
            assertNull(r.state.pairing)
        }

    @Test
    fun revokingAsksFirst() =
        runTest {
            val r = rig()
            val after = handheldStatus(devices = listOf(device(1, revoked = true), device(2)))
            coEvery { r.admin.revoke(1) } returns after
            r.model.revoke(device(1))
            coVerify(exactly = 0) { r.admin.revoke(any()) }
            r.model.answer(true)
            runCurrent()
            assertEquals(listOf(2L), r.state.live.map { it.id })
            assertEquals(listOf(1L), r.state.revoked.map { it.id })
            r.model.toggleRevoked()
            assertTrue(r.state.showRevoked)
        }

    @Test
    fun aLockForgetsThePageAndTriesToVoidTheCode() =
        runTest {
            val r = showing()
            coEvery {
                r.env.f.engine
                    .login(cashier.insz, null)
            } returns cashier
            with(r.env) { loginAs(cashier) }
            assertNull(r.state.status)
            assertNull(r.state.pairing)
            coVerify(exactly = 1) { r.admin.cancelPairing() }
        }

    /** A rig with [payment] on the page. */
    private suspend fun TestScope.open(payment: HandheldPayment = handheldPayment()): HandheldRig {
        val r = rig(who = null)
        coEvery { r.admin.status() } returns handheldStatus(openPayments = 1L)
        coEvery { r.admin.openPayments() } returns listOf(payment)
        with(r.env) { loginAs(admin) }
        assertEquals(listOf(payment), r.state.payments)
        return r
    }

    /** The engine has no open payment any more. */
    private fun HandheldRig.over() = coEvery { admin.status() } returns handheldStatus()

    @Test
    fun withoutAnOpenPaymentTheListIsNotAskedFor() =
        runTest {
            val r = rig()
            assertTrue(r.state.payments.isEmpty())
            coVerify(exactly = 0) { r.admin.openPayments() }
        }

    @Test
    fun aMissedReadOfThePaymentsKeepsThem() =
        runTest {
            val r = open()
            coEvery { r.admin.openPayments() } throws PosException.Internal("busy")
            r.model.startPolling()
            pass(r, HANDHELD_POLL_TICKS)
            r.model.stopPolling()
            assertEquals(1, r.state.payments.size)
            assertNull(r.state.loadError)
        }

    @Test
    fun aChargedPaymentIsSettledWithItsReferenceCardAndPin() =
        runTest {
            val r = open()
            val charged = ManualEftOutcome.Approved("WL-55", ManualCardKind.DEBIT, "Bancontact")
            coEvery {
                r.env.f.engine
                    .eftResolveByHand(7, charged, RESOLUTION_REASON, admin.insz, "1234")
            } returns
                eftPayment(7, EFT_APPROVED, 4_130)
            r.model.resolving(HandheldResolving.Pin(handheldPayment(), HandheldOutcome.Charged("WL-55", HandheldCard.BANCONTACT)))
            r.over()
            r.model.confirmResolving("1234")
            r.model.resolved()
            runCurrent()
            assertNull(r.state.resolving)
            assertTrue(r.state.payments.isEmpty())
            assertEquals(HandheldResolved(R.string.hht_resolve_done_charged, "A-12"), r.state.resolved)
            coVerify(exactly = 0) { r.admin.acknowledgeConflict(any(), any()) }
        }

    @Test
    fun aPaymentWithoutAChargeIsDeclined() =
        runTest {
            val r = open()
            coEvery {
                r.env.f.engine
                    .eftResolveByHand(any(), any(), any(), any(), any())
            } returns eftPayment(7, "declined", 4_130)
            r.model.resolving(HandheldResolving.Pin(handheldPayment(), HandheldOutcome.NotCharged))
            r.model.confirmResolving("1234")
            coVerify(exactly = 1) {
                r.env.f.engine
                    .eftResolveByHand(7, ManualEftOutcome.Declined, RESOLUTION_REASON, admin.insz, "1234")
            }
        }

    @Test
    fun aWrongPinLeavesThePaymentOpen() =
        runTest {
            val r = open(handheldPayment(state = HandheldPaymentState.CONFLICT))
            coEvery { r.admin.acknowledgeConflict(7, "9999") } throws PosException.Coded("pin_wrong", emptyMap())
            r.model.resolving(HandheldResolving.Pin(handheldPayment(), HandheldOutcome.Refunded))
            val refusal = runCatching { r.model.confirmResolving("9999") }.exceptionOrNull()
            assertTrue(refusal is PosException.Coded)
            assertTrue(r.state.resolving is HandheldResolving.Pin)
            assertEquals(1, r.state.payments.size)
        }

    @Test
    fun aRefundedConflictIsAcknowledged() =
        runTest {
            val r = open(handheldPayment(state = HandheldPaymentState.CONFLICT))
            coEvery { r.admin.acknowledgeConflict(7, "1234") } returns Unit
            r.model.resolving(HandheldResolving.Pin(handheldPayment(), HandheldOutcome.Refunded))
            r.over()
            r.model.confirmResolving("1234")
            r.model.resolved()
            runCurrent()
            assertEquals(R.string.hht_resolve_done_refunded, r.state.resolved?.text)
            coVerify(exactly = 0) {
                r.env.f.engine
                    .eftResolveByHand(any(), any(), any(), any(), any())
            }
        }

    @Test
    fun givingUpSettlesNothing() =
        runTest {
            val r = open()
            r.model.resolving(HandheldResolving.Asking(handheldPayment()))
            r.model.confirmResolving("1234")
            r.model.resolving(null)
            runCurrent()
            assertNull(r.state.resolving)
            assertEquals(1, r.state.payments.size)
            coVerify(exactly = 0) {
                r.env.f.engine
                    .eftResolveByHand(any(), any(), any(), any(), any())
            }
        }

    @Test
    fun everyRefusalOfTheAdministrationHasItsText() {
        val codes =
            listOf(
                "handheld_payment_open",
                "handheld_sign_pending",
                "handheld_disabled",
                "handheld_name_invalid",
                "handheld_provider_invalid",
                "too_many_devices",
                "softpos_unvalidated",
                "handheld_ticket_claimed",
            )
        assertTrue(codes.all { handheldRefusalText(it) != null })
        assertNull(handheldRefusalText("something else"))
        assertNull(handheldCode(IllegalStateException()))
    }

    @Test
    fun theCountdownReadsAsMinutesAndSeconds() {
        assertEquals("5:00", countdown(300))
        assertEquals("0:07", countdown(7))
    }

    @Test
    fun aDeviceIsConnectedForAMinuteAfterItWasSeen() {
        assertTrue(isOnline(NOW.minusSeconds(59), NOW))
        assertFalse(isOnline(NOW.minusSeconds(60), NOW))
        assertFalse(isOnline(null, NOW))
    }
}
