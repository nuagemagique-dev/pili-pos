package dev.nuagemagique.pilipos.feature.settings

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import app.cash.turbine.test
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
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
import uniffi.pos_ffi.CatalogIssue
import uniffi.pos_ffi.Channel
import uniffi.pos_ffi.LockReason
import uniffi.pos_ffi.PosEvent
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SessionLocked
import uniffi.pos_ffi.User

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class HubriseViewModelTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private class Rig(
        val env: SettingsEnv,
        val model: HubriseViewModel,
    ) {
        val state get() = model.state.value
        val engine get() = env.f.engine
    }

    private suspend fun TestScope.start(
        who: User? = admin,
        enabled: Boolean = true,
        arrange: (SettingsEnv) -> Unit = {},
    ): Rig {
        val f = settingsFixture(tmp.root, hubrise = enabled)
        stubHubriseReads(f.engine)
        val env = settingsEnv(f, context)
        arrange(env)
        openEngine(env)
        if (who != null) with(env) { loginAs(who) }
        val model = HubriseViewModel(env.entry)
        runCurrent()
        return Rig(env, model)
    }

    private fun failure(code: String = "boom") = PosException.Coded(code, emptyMap())

    // ── Active or not ─────────────────────────────────────────────

    @Test
    fun aDisabledSwitchMakesThePanelInertAndCallsNothing() =
        runTest {
            val r = start(enabled = false)

            assertFalse(r.state.active)
            assertNull(r.state.status)
            coVerify(exactly = 0) { r.engine.onlineOrdersStatus() }

            r.model.pullNow()
            r.model.exportCatalog()
            r.model.saveChannel(channel())
            r.model.setNewChannel("Uber")
            r.model.addChannel()
            runCurrent()

            coVerify(exactly = 0) { r.engine.pullOnlineOrders() }
            coVerify(exactly = 0) { r.engine.exportCatalog() }
            coVerify(exactly = 0) { r.engine.hubriseSetChannel(any()) }
            r.model.load()
            coVerify(exactly = 0) { r.engine.onlineOrdersStatus() }
        }

    @Test
    fun switchingOnLoadsThePanelAndSwitchingOffForgetsIt() =
        runTest {
            val r = start(enabled = false)
            coEvery { r.engine.setHubriseEnabled(true) } returns integrationsOf(true)

            r.env.integrations.setHubriseEnabled(true)
            runCurrent()

            assertTrue(r.state.active)
            assertTrue(r.state.configured)
            assertEquals(listOf(channel()), r.state.channels)

            coEvery { r.engine.setHubriseEnabled(false) } returns integrationsOf(false)
            r.env.integrations.setHubriseEnabled(false)
            runCurrent()

            assertFalse(r.state.active)
            assertNull(r.state.status)
            assertTrue(r.state.channels.isEmpty())
        }

    @Test
    fun anEnabledSwitchLoadsTheLinkAndTheChannels() =
        runTest {
            val r = start()

            assertTrue(r.state.active)
            assertTrue(r.state.isManager)
            assertEquals(onlineStatus(), r.state.status)
            assertEquals(LinkState.OK, r.state.linkState)
            assertEquals(listOf(channel()), r.state.channels)
            assertNull(r.state.error)
        }

    @Test
    fun aNonManagerDoesNotGetTheChannels() =
        runTest {
            val r = start(who = cashier)

            assertFalse(r.state.isManager)
            assertTrue(r.state.channels.isEmpty())
            coVerify(exactly = 0) { r.engine.hubriseListChannels() }
        }

    @Test
    fun anInstallationWithoutPiliApiHasNoChannelsToList() =
        runTest {
            val r = start { env -> coEvery { env.f.engine.onlineOrdersStatus() } returns onlineStatus(configured = false) }

            assertFalse(r.state.configured)
            assertEquals(LinkState.OFF, r.state.linkState)
            coVerify(exactly = 0) { r.engine.hubriseListChannels() }
        }

    @Test
    fun aFailingStatusShowsTheError() =
        runTest {
            val r = start { env -> coEvery { env.f.engine.onlineOrdersStatus() } throws failure() }

            assertNotNull(r.state.error)
            assertNull(r.state.status)
            coVerify(exactly = 0) { r.engine.hubriseListChannels() }
        }

    @Test
    fun theLinkStateFollowsTheHeaderLight() {
        fun state(status: uniffi.pos_ffi.OnlineOrdersStatus?) = HubriseUiState(status = status).linkState

        assertEquals(LinkState.OFF, state(null))
        assertEquals(LinkState.OFF, state(onlineStatus(configured = false)))
        assertEquals(LinkState.OK, state(onlineStatus()))
        assertEquals(LinkState.OK, state(onlineStatus(pending = 3L)))
        assertEquals(LinkState.WARN, state(onlineStatus(lastError = "timeout")))
        assertEquals(LinkState.WARN, state(onlineStatus(staleOrders = 2L)))
        assertEquals(LinkState.WARN, state(onlineStatus(pending = 3L, outboxError = "502")))
        assertEquals(LinkState.ERR, state(onlineStatus(authError = true)))
        assertEquals(LinkState.ERR, state(onlineStatus(parked = 1L)))
        assertEquals(LinkState.ERR, state(onlineStatus(failedOrders = 1L)))
    }

    // ── Pull ──────────────────────────────────────────────────────

    @Test
    fun pullingToastsTheCountSendsAnEffectAndReadsTheLinkAgain() =
        runTest {
            val r = start()
            coEvery { r.engine.pullOnlineOrders() } returns 2L

            r.model.effects.test {
                r.model.pullNow()
                runCurrent()

                assertEquals(HubriseEffect.Pulled(2L), awaitItem())
            }

            assertEquals(ToastVariant.Success, r.env.lastToast().variant)
            assertEquals(r.env.text("online_orders_pulled", mapOf("count" to 2L)), r.env.lastToast().message)
            assertFalse(r.state.pulling)
            coVerify(exactly = 2) { r.engine.onlineOrdersStatus() }
        }

    @Test
    fun aFailedPullShowsAndToastsTheError() =
        runTest {
            val r = start()
            val refusal = failure("hubrise_unreachable")
            coEvery { r.engine.pullOnlineOrders() } throws refusal

            r.model.pullNow()
            runCurrent()

            assertEquals(r.env.describe(refusal), r.state.error)
            assertEquals(ToastVariant.Error, r.env.lastToast().variant)
            assertFalse(r.state.pulling)
        }

    // ── Catalog export ────────────────────────────────────────────

    @Test
    fun anExportToastsWhatWasSentAndKeepsTheAnswer() =
        runTest {
            val r = start()
            coEvery { r.engine.exportCatalog() } returns exportOutcome()

            r.model.exportCatalog()
            runCurrent()

            coVerify(exactly = 1) { r.engine.exportCatalog() }
            assertEquals(ToastVariant.Success, r.env.lastToast().variant)
            assertEquals(
                r.env.text("catalog_export_done", mapOf("products" to 5L, "categories" to 2L)),
                r.env.lastToast().message,
            )
            assertEquals(exportOutcome(), r.state.lastExport)
            assertFalse(r.state.exporting)
            coVerify(exactly = 2) { r.engine.onlineOrdersStatus() }
        }

    @Test
    fun anExportWithIssuesIsAnErrorToast() =
        runTest {
            val r = start()
            val outcome = exportOutcome(listOf(CatalogIssue("pos-i3", "price missing")))
            coEvery { r.engine.exportCatalog() } returns outcome

            r.model.exportCatalog()
            runCurrent()

            assertEquals(ToastVariant.Error, r.env.lastToast().variant)
            assertEquals(outcome, r.state.lastExport)
        }

    @Test
    fun aRefusedExportShowsTheErrorAndDropsTheLastAnswer() =
        runTest {
            val r = start()
            coEvery { r.engine.exportCatalog() } returns exportOutcome()
            r.model.exportCatalog()
            runCurrent()
            val refusal = failure("hubrise_refused")
            coEvery { r.engine.exportCatalog() } throws refusal

            r.model.exportCatalog()
            runCurrent()

            assertEquals(r.env.describe(refusal), r.state.error)
            assertNull(r.state.lastExport)
            assertFalse(r.state.exporting)
        }

    // ── Channels ──────────────────────────────────────────────────

    @Test
    fun savingAChannelToastsTheReleasedOrdersSendsAnEffectAndReloads() =
        runTest {
            val r = start()
            val web = channel("Shop", kind = ChannelKind.WEBSHOP, payment = ChannelPayment.ONLINE)
            coEvery { r.engine.hubriseSetChannel(web) } returns 3L

            r.model.effects.test {
                r.model.saveChannel(web)
                runCurrent()

                assertEquals(HubriseEffect.ChannelSaved(3L), awaitItem())
            }

            assertEquals(ToastVariant.Success, r.env.lastToast().variant)
            assertEquals(r.env.text("hubrise_channel_saved", mapOf("count" to 3L)), r.env.lastToast().message)
            coVerify(exactly = 2) { r.engine.hubriseListChannels() }
        }

    @Test
    fun aRefusedChannelShowsTheErrorAndReloadsTheList() =
        runTest {
            val r = start()
            val refusal = failure("bad_channel")
            coEvery { r.engine.hubriseSetChannel(any()) } throws refusal

            r.model.saveChannel(channel("X"))
            runCurrent()

            assertEquals(r.env.describe(refusal), r.state.error)
            coVerify(exactly = 2) { r.engine.hubriseListChannels() }
        }

    @Test
    fun aNewChannelIsAPlatformPaidByAppWithoutTheServiceCharge() =
        runTest {
            val r = start()
            val expected = Channel("Uber Eats", "platform", "APP", "exclude")
            coEvery { r.engine.hubriseSetChannel(expected) } returns 0L

            r.model.setNewChannel("  Uber Eats ")
            assertEquals("  Uber Eats ", r.state.newChannel)
            r.model.addChannel()
            runCurrent()

            coVerify(exactly = 1) { r.engine.hubriseSetChannel(expected) }
            assertEquals("", r.state.newChannel)
        }

    @Test
    fun aBlankNewChannelIsIgnored() =
        runTest {
            val r = start()

            r.model.setNewChannel("   ")
            r.model.addChannel()
            runCurrent()

            coVerify(exactly = 0) { r.engine.hubriseSetChannel(any()) }
        }

    @Test
    fun changingAChannelSettingSavesTheChangedChannel() =
        runTest {
            val r = start()
            val base = channel("Deliveroo")
            coEvery { r.engine.hubriseSetChannel(any()) } returns 0L

            r.model.setChannelKind(base, ChannelKind.WEBSHOP)
            r.model.setChannelPayment(base, ChannelPayment.ONLINE)
            r.model.setChannelChargePolicy(base, ChargePolicy.INCLUDE)
            runCurrent()

            coVerify { r.engine.hubriseSetChannel(Channel("Deliveroo", "webshop", "ONLINE", "exclude")) }
            coVerify { r.engine.hubriseSetChannel(Channel("Deliveroo", "platform", "ONLINE", "exclude")) }
            coVerify { r.engine.hubriseSetChannel(Channel("Deliveroo", "platform", "APP", "include")) }
        }

    @Test
    fun theKindDecidesThePaymentType() {
        val platform = channel(kind = ChannelKind.WEBSHOP, payment = ChannelPayment.ONLINE).withKind(ChannelKind.PLATFORM)
        val webshop = channel().withKind(ChannelKind.WEBSHOP)

        assertEquals(ChannelPayment.APP, platform.paymentType)
        assertEquals(ChannelPayment.ONLINE, webshop.paymentType)
    }

    // ── Events ────────────────────────────────────────────────────

    @Test
    fun aResyncReloadsTheLink() =
        runTest {
            val r = start()

            r.env.feed.send(PosEvent.Resync(missed = 2L))
            runCurrent()

            coVerify(exactly = 2) { r.engine.onlineOrdersStatus() }
        }

    @Test
    fun anOtherEventChangesNothing() =
        runTest {
            val r = start()

            r.env.feed.send(PosEvent.SessionLocked(SessionLocked(LockReason.IDLE, null, null)))
            runCurrent()

            coVerify(exactly = 1) { r.engine.onlineOrdersStatus() }
        }

    @Test
    fun theEventsAreIgnoredWhileTheSwitchIsOff() =
        runTest {
            val r = start(enabled = false)

            r.env.feed.send(PosEvent.Resync(missed = 1L))
            runCurrent()

            coVerify(exactly = 0) { r.engine.onlineOrdersStatus() }
        }
}
