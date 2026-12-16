package dev.nuagemagique.pilipos.feature.settings.menusync

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.feature.settings.SettingsEnv
import dev.nuagemagique.pilipos.feature.settings.admin
import dev.nuagemagique.pilipos.feature.settings.cashier
import dev.nuagemagique.pilipos.feature.settings.openEngine
import dev.nuagemagique.pilipos.feature.settings.settingsEnv
import dev.nuagemagique.pilipos.feature.settings.settingsFixture
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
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
import uniffi.pos_ffi.CatalogSyncStatus
import uniffi.pos_ffi.PosEvent
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.User

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class MenuSyncViewModelTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private class Rig(
        val env: SettingsEnv,
        val model: MenuSyncViewModel,
    ) {
        val state get() = model.state.value
        val engine get() = env.f.engine
    }

    private suspend fun TestScope.start(
        who: User? = admin,
        status: CatalogSyncStatus = syncStatus(),
    ): Rig {
        val f = settingsFixture(tmp.root)
        coEvery { f.engine.catalogSyncStatus() } returns status
        coEvery { f.engine.syncCatalogNow() } returns syncOutcome()
        val env = settingsEnv(f, context)
        openEngine(env)
        if (who != null) with(env) { loginAs(who) }
        val model = MenuSyncViewModel(env.entry)
        runCurrent()
        return Rig(env, model)
    }

    @Test
    fun aManagerLoadsTheStatusAtStart() =
        runTest {
            val r = start(status = syncStatus(pending = 2L))

            assertTrue(r.state.isManager)
            assertEquals(2L, r.state.status?.pending)
            assertEquals(SyncState.Pending, r.state.state)
            assertNull(r.state.loadError)
        }

    @Test
    fun aCashierLoadsNothing() =
        runTest {
            val r = start(who = cashier)

            assertFalse(r.state.shown)
            assertNull(r.state.status)
            coVerify(exactly = 0) { r.engine.catalogSyncStatus() }
        }

    @Test
    fun twoPressesWhileAPassRunsMakeOneCall() =
        runTest {
            val r = start()
            val gate = CompletableDeferred<Unit>()
            coEvery { r.engine.syncCatalogNow() } coAnswers {
                gate.await()
                syncOutcome()
            }

            r.model.syncNow()
            runCurrent()
            assertTrue(r.state.syncing)
            r.model.syncNow()
            runCurrent()
            gate.complete(Unit)
            runCurrent()

            coVerify(exactly = 1) { r.engine.syncCatalogNow() }
            assertFalse(r.state.syncing)
            assertEquals(r.env.text("menu_sync_done", mapOf("sent" to 3L, "received" to 2L)), r.env.lastToast().message)
            assertEquals(ToastVariant.Success, r.env.lastToast().variant)
        }

    @Test
    fun theStatusIsReadAgainAfterAPassAndAfterARefusal() =
        runTest {
            val r = start(status = syncStatus(pending = 3L))
            coEvery { r.engine.catalogSyncStatus() } returns syncStatus()

            r.model.syncNow()
            runCurrent()
            assertEquals(SyncState.Ok, r.state.state)
            coVerify(exactly = 2) { r.engine.catalogSyncStatus() }

            coEvery { r.engine.syncCatalogNow() } throws PosException.Coded("hubrise_not_configured", emptyMap())
            r.model.syncNow()
            runCurrent()

            coVerify(exactly = 3) { r.engine.catalogSyncStatus() }
            assertEquals(ToastVariant.Error, r.env.lastToast().variant)
            assertFalse(r.state.syncing)
        }

    @Test
    fun anUnreachableServerToastsTheMenuTextWithItsDetail() =
        runTest {
            val r = start()
            coEvery { r.engine.syncCatalogNow() } returns syncOutcome(error = "hubrise_unreachable", errorDetail = "connexion refusée")

            r.model.syncNow()
            runCurrent()

            val toast = r.env.lastToast()
            assertEquals(r.env.text("menu_sync_unreachable", mapOf("detail" to "connexion refusée")), toast.message)
            assertEquals(ToastVariant.Error, toast.variant)
        }

    @Test
    fun theFirstSyncDoneIsSaidAsSuch() =
        runTest {
            val r = start(status = syncStatus(baseline = "none"))
            coEvery { r.engine.syncCatalogNow() } returns syncOutcome(firstSyncDone = true)

            r.model.syncNow()
            runCurrent()

            assertEquals(r.env.text("menu_sync_first_done"), r.env.lastToast().message)
        }

    @Test
    fun aResyncAndAMenuChangeReloadTheStatus() =
        runTest {
            val r = start()

            r.env.feed.send(PosEvent.Resync(missed = 1L))
            runCurrent()
            coVerify(exactly = 2) { r.engine.catalogSyncStatus() }

            r.env.feed.send(PosEvent.MenuChanged(applied = 0L, soldOut = 2L))
            runCurrent()
            coVerify(exactly = 3) { r.engine.catalogSyncStatus() }
        }

    @Test
    fun aFailingLoadKeepsTheStatusAndTheRetryClearsTheError() =
        runTest {
            val r = start(status = syncStatus(pending = 1L))
            coEvery { r.engine.catalogSyncStatus() } throws PosException.Coded("forbidden", emptyMap())

            r.model.load()
            runCurrent()
            assertNotNull(r.state.loadError)
            assertEquals(1L, r.state.status?.pending)

            coEvery { r.engine.catalogSyncStatus() } returns syncStatus()
            r.model.retry()
            runCurrent()
            assertNull(r.state.loadError)
            assertEquals(0L, r.state.status?.pending)
        }

    @Test
    fun theErrorBannerTextComesWithTheStatus() =
        runTest {
            val r = start(status = syncStatus(error = "catalog_sync_refused", errorDetail = "HTTP 422"))

            assertEquals(SyncState.Error, r.state.state)
            assertEquals(r.env.text("err_catalog_sync_refused", mapOf("detail" to "HTTP 422")), r.state.errorText)
        }

    @Test
    fun theStatusIsReadEveryThirtySecondsWhilePolling() =
        runTest {
            val r = start()
            r.model.startPolling()
            r.model.startPolling()
            runCurrent()
            coVerify(exactly = 1) { r.engine.catalogSyncStatus() }

            advanceTimeBy(STATUS_REFRESH_MS + 1L)
            runCurrent()
            coVerify(exactly = 2) { r.engine.catalogSyncStatus() }

            // Stopped: a periodic read never lets the test scheduler go idle.
            r.model.stopPolling()
            advanceTimeBy(STATUS_REFRESH_MS * 2L)
            runCurrent()
            coVerify(exactly = 2) { r.engine.catalogSyncStatus() }
        }
}
