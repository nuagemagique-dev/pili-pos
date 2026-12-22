package dev.nuagemagique.pilipos.feature.settings.fdmtoken

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.feature.settings.SettingsEnv
import dev.nuagemagique.pilipos.feature.settings.admin
import dev.nuagemagique.pilipos.feature.settings.cashier
import dev.nuagemagique.pilipos.feature.settings.openEngine
import dev.nuagemagique.pilipos.feature.settings.settingsEnv
import dev.nuagemagique.pilipos.feature.settings.settingsFixture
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
import uniffi.pos_ffi.FdmTokenState
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.User

private const val TOKEN = "abcd-efgh-jkmn-pqrs-abcd-efgh-jkmn-pqrs"

/** The FDM token panel model: who loads it, and that the token goes to the engine and stays nowhere else. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class FdmTokenViewModelTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val none = FdmTokenState(present = false, entered = false, changedAt = null, changedBy = null)
    private val entered = FdmTokenState(present = true, entered = true, changedAt = "2026-12-22 13:05:00", changedBy = "Alice")

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private class Rig(
        val env: SettingsEnv,
        val model: FdmTokenViewModel,
    ) {
        val state get() = model.state.value
        val engine get() = env.f.engine
    }

    private suspend fun TestScope.start(who: User? = admin): Rig {
        val f = settingsFixture(tmp.root)
        coEvery { f.engine.getFdmTokenState() } returns none
        val env = settingsEnv(f, context)
        openEngine(env)
        if (who != null) with(env) { loginAs(who) }
        val model = FdmTokenViewModel(env.entry)
        runCurrent()
        return Rig(env, model)
    }

    @Test
    fun aCashierLoadsNothingAndCannotOpenTheKeypad() =
        runTest {
            val r = start(who = cashier)

            r.model.enter()
            runCurrent()

            assertNull(r.state.stored)
            assertFalse(r.state.entering)
            coVerify(exactly = 0) { r.engine.getFdmTokenState() }
        }

    @Test
    fun theTokenGoesToTheEngineTheFdmIsAskedAgainAndTheStateDoesNotHoldIt() =
        runTest {
            val r = start()
            assertEquals(none, r.state.stored)
            coEvery { r.engine.setFdmToken(any()) } returns entered

            r.model.enter()
            runCurrent()
            assertTrue(r.state.entering)
            r.model.confirm(TOKEN)
            runCurrent()

            coVerify(exactly = 1) { r.engine.setFdmToken(TOKEN) }
            coVerify(exactly = 1) { r.engine.fdmCheckNow() }
            assertEquals(entered, r.state.stored)
            assertTrue(r.state.saved)
            assertFalse(r.state.entering || r.state.busy)
            assertFalse(r.state.toString().contains(TOKEN))
        }

    @Test
    fun aRefusalIsShownAndTheFdmIsNotAsked() =
        runTest {
            val r = start()
            coEvery { r.engine.setFdmToken(any()) } throws PosException.Coded("fdm_token_invalid", emptyMap())

            r.model.confirm("not a token at all")
            runCurrent()

            assertNotNull(r.state.error)
            assertFalse(r.state.saved || r.state.busy)
            assertEquals(none, r.state.stored)
            coVerify(exactly = 0) { r.engine.fdmCheckNow() }
        }

    @Test
    fun cancelClosesTheKeypadAndSendsNothing() =
        runTest {
            val r = start()

            r.model.enter()
            r.model.cancel()
            runCurrent()

            assertFalse(r.state.entering)
            coVerify(exactly = 0) { r.engine.setFdmToken(any()) }
        }
}
