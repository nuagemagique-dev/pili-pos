package dev.nuagemagique.pilipos.feature.settings.service

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.feature.settings.SettingsEnv
import dev.nuagemagique.pilipos.feature.settings.admin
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
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.ServiceSettings

/** The model of the panel "Service": read, both choices, refusals. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class ServiceViewModelTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val stored = ServiceSettings(returnToTables = true, tableWaitMinutes = 30)

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private class Rig(
        val env: SettingsEnv,
        val model: ServiceViewModel,
    ) {
        val state get() = model.state.value
        val engine get() = env.f.engine
    }

    private suspend fun TestScope.start(login: Boolean = true): Rig {
        val f = settingsFixture(tmp.root)
        coEvery { f.engine.getServiceSettings() } returns stored
        coEvery { f.engine.setServiceSettings(any()) } answers { firstArg() }
        val env = settingsEnv(f, context)
        openEngine(env)
        if (login) with(env) { loginAs(admin) }
        val model = ServiceViewModel(env.entry)
        runCurrent()
        return Rig(env, model)
    }

    @Test
    fun aManagerSeesTheStoredSettings() =
        runTest {
            assertEquals(ServiceUiState(settings = stored), start().state)
        }

    @Test
    fun withoutAManagerNothingIsRead() =
        runTest {
            val r = start(login = false)

            assertNull(r.state.settings)
            coVerify(exactly = 0) { r.engine.getServiceSettings() }
        }

    @Test
    fun aChoiceIsStoredAtOnceAndKeepsTheOther() =
        runTest {
            val r = start()

            r.model.setReturnToTables(false)
            runCurrent()
            r.model.setWaitMinutes(0L)
            runCurrent()

            coVerify(exactly = 1) { r.engine.setServiceSettings(ServiceSettings(false, 30)) }
            coVerify(exactly = 1) { r.engine.setServiceSettings(ServiceSettings(false, 0)) }
            assertEquals(ServiceSettings(false, 0), r.state.settings)
            assertFalse(r.state.busy)
        }

    @Test
    fun theChoiceInForceIsNotSentAgain() =
        runTest {
            val r = start()

            r.model.setWaitMinutes(30L)
            runCurrent()

            coVerify(exactly = 0) { r.engine.setServiceSettings(any()) }
        }

    @Test
    fun aRefusalIsShownAndTheStoredValueStays() =
        runTest {
            val r = start()
            val refused = PosException.Coded("service_settings_invalid", mapOf("min" to "5", "max" to "180"))
            coEvery { r.engine.setServiceSettings(any()) } throws refused

            r.model.setWaitMinutes(60L)
            runCurrent()

            assertEquals(stored, r.state.settings)
            assertNotNull(r.state.error)
            assertFalse(r.state.busy)
        }

    @Test
    fun aStoredTimeOutsideTheChoicesIsOfferedToo() {
        assertEquals(listOf(0L, 15L, 20L, 30L, 45L, 60L), waitChoices(30L))
        assertEquals(listOf(0L, 15L, 20L, 25L, 30L, 45L, 60L), waitChoices(25L))
    }
}
