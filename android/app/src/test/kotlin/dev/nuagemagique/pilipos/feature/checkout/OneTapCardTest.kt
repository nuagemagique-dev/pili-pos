package dev.nuagemagique.pilipos.feature.checkout

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.engine.EngineFixture
import dev.nuagemagique.pilipos.ui.fdm.health
import dev.nuagemagique.pilipos.ui.input.unhurried
import dev.nuagemagique.pilipos.ui.state.EFT_APPROVED
import dev.nuagemagique.pilipos.ui.state.EFT_DECLINED
import dev.nuagemagique.pilipos.ui.state.EFT_UNKNOWN
import dev.nuagemagique.pilipos.ui.state.HeldPart
import dev.nuagemagique.pilipos.ui.state.eftPayment
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.CheckoutResult
import uniffi.pos_ffi.EftPayment
import uniffi.pos_ffi.FdmHealth
import uniffi.pos_ffi.FdmSeverity
import uniffi.pos_ffi.PaymentMethod
import uniffi.pos_ffi.PaymentPart

/** "Carte" in the cart: the whole total by card without another tap, and every case where the checkout must wait. */
@OptIn(ExperimentalCoroutinesApi::class)
@Suppress("TooManyFunctions")
@RunWith(RobolectricTestRunner::class)
class OneTapCardTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val wholeByCard = listOf(PaymentPart(PaymentMethod.CARD, TOTAL))

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    /** A checkout opened by the "Carte" button of a cart that showed [shownCents]. */
    @Suppress("LongParameterList")
    private suspend fun TestScope.tapped(
        shownCents: Long = TOTAL,
        terminal: String? = null,
        reading: FdmHealth = health(),
        listed: List<EftPayment> = emptyList(),
        engine: EngineFixture.() -> Unit = {},
        uptime: () -> Long = unhurried(),
        beforeModel: suspend (CheckoutEntryPoint) -> Unit = { it.sales().armCard(ORDER_ID, shownCents) },
    ): CheckoutRig {
        val f = checkoutFixture(tmp.root, TOTAL)
        coEvery { f.engine.getSettings() } returns posSettings().copy(paymentTerminal = terminal)
        coEvery { f.engine.listEftPayments(ORDER_ID) } returns listed
        coEvery { f.engine.fdmHealth() } returns reading
        coEvery { f.engine.checkout(ORDER_ID, any(), any()) } returns sale()
        f.engine()
        return startCheckout(f, context, uptime = uptime, beforeModel = {
            runCurrent()
            beforeModel(it)
        })
    }

    private fun CheckoutRig.nothingPaid() {
        coVerify(exactly = 0) { f.engine.checkout(any(), any(), any()) }
        coVerify(exactly = 0) { f.engine.eftPay(any(), any()) }
        assertEquals(CheckoutStep.PAY, state.step)
    }

    @Test
    fun theWholeTotalIsTakenByCardOnceWithThePaperTicket() =
        runTest {
            val r = tapped()

            coVerify(exactly = 1) { r.f.engine.checkout(ORDER_ID, wholeByCard, null) }
            assertEquals(CheckoutStep.DONE, r.state.step)
        }

    /** On the till the checkout opens a few milliseconds after the tap, while its buttons are still held (2026-12-26). */
    @Test
    fun theCheckoutPaysAtOnceWhileItsButtonsAreStillHeld() =
        runTest {
            val r = tapped(uptime = { 5_000L })

            coVerify(exactly = 1) { r.f.engine.checkout(ORDER_ID, wholeByCard, null) }
            assertEquals(CheckoutStep.DONE, r.state.step)
        }

    @Test
    fun theSecondHalfOfADoubleTapDoesNotChargeTheCardAgain() =
        runTest {
            var now = 5_000L
            val answer = CompletableDeferred<EftPayment>()
            val r =
                tapped(
                    terminal = "worldline_terminal_api",
                    engine = { coEvery { engine.eftPay(ORDER_ID, TOTAL) } coAnswers { answer.await() } },
                    uptime = { now },
                )
            coVerify(exactly = 1) { r.f.engine.eftPay(ORDER_ID, TOTAL) }

            now += 200
            assertFalse(r.sales.armCard(ORDER_ID, TOTAL))
            r.model.validate()
            runCurrent()
            answer.complete(eftPayment(11, EFT_DECLINED, TOTAL))
            runCurrent()
            r.model.validate()
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.eftPay(ORDER_ID, TOTAL) }
            coVerify(exactly = 0) { r.f.engine.checkout(any(), any(), any()) }
        }

    /** The back button of the checkout comes where "Carte" was in the cart: the second tap left a table charged and not sold. */
    @Test
    fun theSecondHalfOfADoubleTapDoesNotLeaveTheCheckout() =
        runTest {
            var now = 5_000L
            val r = tapped(uptime = { now })

            now += 200
            r.model.back()
            runCurrent()
            assertTrue(r.effects.isEmpty())

            now += 700
            r.model.back()
            runCurrent()
            assertEquals(listOf<CheckoutEffect>(CheckoutEffect.BackToOrder(ORDER_ID)), r.effects)
        }

    @Test
    fun aLinkedTerminalIsAskedForTheTotalAndTheSaleCarriesItsPayment() =
        runTest {
            val answer = CompletableDeferred<EftPayment>()
            val r =
                tapped(
                    terminal = "worldline_terminal_api",
                    engine = { coEvery { engine.eftPay(ORDER_ID, TOTAL) } coAnswers { answer.await() } },
                )
            coVerify(exactly = 1) { r.f.engine.eftPay(ORDER_ID, TOTAL) }
            coVerify(exactly = 0) { r.f.engine.checkout(any(), any(), any()) }

            answer.complete(eftPayment(11, EFT_APPROVED, TOTAL))
            runCurrent()
            coVerify(exactly = 1) {
                r.f.engine.checkout(ORDER_ID, listOf(PaymentPart(PaymentMethod.CARD, TOTAL, 11L)), null)
            }
        }

    @Test
    fun aDeclinedCardStaysOnTheCheckoutAndIsNotAskedAgain() =
        runTest {
            val r =
                tapped(
                    terminal = "worldline_terminal_api",
                    engine = { coEvery { engine.eftPay(ORDER_ID, TOTAL) } returns eftPayment(12, EFT_DECLINED, TOTAL) },
                )

            coVerify(exactly = 1) { r.f.engine.eftPay(ORDER_ID, TOTAL) }
            coVerify(exactly = 0) { r.f.engine.checkout(any(), any(), any()) }
            assertEquals(CheckoutStep.PAY, r.state.step)
            assertEquals(PaymentMethod.CARD, r.state.method)
        }

    @Test
    fun aRefusedSaleShowsItsErrorAndIsNotSentAgain() =
        runTest {
            val r =
                tapped(
                    engine = {
                        coEvery { engine.checkout(ORDER_ID, any(), any()) } returns
                            sale(success = false, fiscalEventId = null, error = "FDM_OFFLINE")
                    },
                )

            coVerify(exactly = 1) { r.f.engine.checkout(any(), any(), any()) }
            assertEquals(CheckoutStep.PAY, r.state.step)
            assertTrue(!r.state.error.isNullOrEmpty())
        }

    @Test
    fun withoutTheFdmNothingIsPaidAndTheReasonIsSaid() =
        runTest {
            val r = tapped(reading = health(FdmSeverity.BLOCKING, code = "FDM_OFFLINE"))

            r.nothingPaid()
            assertEquals(PaymentMethod.CARD, r.state.method)
            assertEquals(
                "Le FDM ne répond pas. Vérifiez qu'il est allumé et branché.",
                r.toasts.toasts.value.single().message,
            )
        }

    @Test
    fun aTotalThatChangedSinceTheTapWaitsForTheOperator() =
        runTest {
            val r = tapped(shownCents = TOTAL - 100)

            r.nothingPaid()
            assertEquals(PaymentMethod.CARD, r.state.method)
            assertEquals(TOTAL, r.state.entryCents)
        }

    @Test
    fun aPartAlreadyTakenWaitsForTheOperator() =
        runTest {
            val r =
                tapped(beforeModel = {
                    it.order().holdParts(ORDER_ID, listOf(HeldPart(PaymentMethod.CASH, 500, 0L)))
                    it.sales().armCard(ORDER_ID, TOTAL)
                })

            r.nothingPaid()
            assertEquals(1, r.state.taken.size)
        }

    @Test
    fun aTerminalPaymentWithoutAnswerWaitsForTheOperator() =
        runTest {
            val r = tapped(terminal = "worldline_terminal_api", listed = listOf(eftPayment(9, EFT_UNKNOWN, TOTAL)))

            r.nothingPaid()
        }

    @Test
    fun aCheckoutOpenedToChooseStartsInCashAndPaysNothing() =
        runTest {
            val r =
                tapped(beforeModel = {
                    it.sales().armCard(ORDER_ID, TOTAL)
                    it.sales().disarm()
                })

            r.nothingPaid()
            assertEquals(PaymentMethod.CASH, r.state.method)
        }

    @Test
    fun aCheckoutOpenedWhileNobodyIsLoggedInNeverPaysLater() =
        runTest {
            val f = checkoutFixture(tmp.root, TOTAL)
            coEvery { f.engine.fdmHealth() } returns health()
            val r = startCheckout(f, context, user = null, beforeModel = { it.sales().armCard(ORDER_ID, TOTAL) })
            r.login()
            runCurrent()

            r.nothingPaid()
        }

    // ── The request itself ────────────────────────────────────────

    @Test
    fun theRequestIsTakenOnceByItsOwnOrderAndForgottenAfterFiveSeconds() =
        runTest {
            val sales = tapped(beforeModel = {}).sales
            var now = 10_000L
            sales.clock = { now }

            assertTrue(sales.armCard(ORDER_ID, TOTAL))
            assertEquals(TOTAL, sales.takeArmed(ORDER_ID))
            assertNull(sales.takeArmed(ORDER_ID))

            now += CARD_DOUBLE_TAP_MS
            assertTrue(sales.armCard(ORDER_ID, TOTAL))
            assertNull(sales.takeArmed(ORDER_ID + 1))

            now += CARD_DOUBLE_TAP_MS
            assertTrue(sales.armCard(ORDER_ID, TOTAL))
            now += CARD_ARM_MS + 1
            assertNull(sales.takeArmed(ORDER_ID))
        }

    @Test
    fun aDoubleTapIsOneTap() =
        runTest {
            val sales = tapped(beforeModel = {}).sales
            var now = 10_000L
            sales.clock = { now }

            assertTrue(sales.armCard(ORDER_ID, TOTAL))
            assertEquals(TOTAL, sales.takeArmed(ORDER_ID))
            now += 200
            assertFalse(sales.armCard(ORDER_ID, TOTAL))
            assertNull(sales.takeArmed(ORDER_ID))
        }

    @Test
    fun anOrderWhoseSaleIsBeingSignedTakesNoOther() =
        runTest {
            val r = tapped(beforeModel = {})
            val gate = CompletableDeferred<CheckoutResult>()
            coEvery { r.f.engine.checkout(ORDER_ID, any(), any()) } coAnswers { gate.await() }
            r.sales.start(SaleRequest(ORDER_ID, false, wholeByCard, null, TOTAL, 0L))
            runCurrent()

            assertTrue(r.sales.armCard(ORDER_ID, TOTAL))
            assertNull(r.sales.takeArmed(ORDER_ID))
            gate.complete(sale())
        }

    private companion object {
        const val TOTAL = 1_152L
    }
}
