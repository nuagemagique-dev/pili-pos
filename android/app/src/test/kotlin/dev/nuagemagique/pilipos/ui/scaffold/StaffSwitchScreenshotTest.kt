package dev.nuagemagique.pilipos.ui.scaffold

import androidx.compose.runtime.Composable
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import com.github.takahirom.roborazzi.captureRoboImage
import dev.nuagemagique.pilipos.feature.login.CheckId
import dev.nuagemagique.pilipos.feature.login.CheckState
import dev.nuagemagique.pilipos.feature.login.LoginCallbacks
import dev.nuagemagique.pilipos.feature.login.LoginContent
import dev.nuagemagique.pilipos.feature.login.LoginUiState
import dev.nuagemagique.pilipos.feature.login.StartupCheck
import dev.nuagemagique.pilipos.feature.login.shift
import dev.nuagemagique.pilipos.feature.login.user
import dev.nuagemagique.pilipos.feature.settings.SettingsCallbacks
import dev.nuagemagique.pilipos.feature.settings.SettingsContent
import dev.nuagemagique.pilipos.feature.settings.SettingsSlots
import dev.nuagemagique.pilipos.feature.settings.managerState
import dev.nuagemagique.pilipos.feature.settings.staffswitch.StaffSwitchSection
import dev.nuagemagique.pilipos.feature.settings.staffswitch.StaffSwitchUiState
import dev.nuagemagique.pilipos.feature.tables.TablesCallbacks
import dev.nuagemagique.pilipos.feature.tables.TablesContent
import dev.nuagemagique.pilipos.feature.tables.TablesUiState
import dev.nuagemagique.pilipos.feature.tables.table
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.fdm.FdmUiState
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.UserRole
import java.time.Instant

private const val ANNA = "85010100123"
private const val BOB = "90020200234"
private const val CHEN = "95030300345"

/** Goldens of the staff switch at 1920 x 1080 dp: the active name, the user menu, the login, the panel, the end of shift. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class StaffSwitchScreenshotTest {
    @get:Rule
    val rule = createComposeRule()

    private val catalog = I18nTestSupport.catalog()

    private val header =
        HeaderUiState(area = HeaderArea.TABLES, userName = "Anna", roleKey = "role_admin", isManager = true, staffSwitch = true)

    private val now = Instant.parse("2026-10-09T10:30:00Z")
    private val tables =
        (1..20).map { number ->
            when (number) {
                2 -> table(2, orderId = 40, lines = 3, totalCents = 2_550, openedAt = "2026-10-09 10:00:00")
                6 -> table(6, orderId = 42, lines = 1, totalCents = 450, openedAt = "2026-10-09 10:26:00")
                12 -> table(12, orderId = 44, lines = 4, totalCents = 6_200, openedAt = "2026-10-09 10:10:00")
                else -> table(number)
            }
        }

    private fun capture(
        name: String,
        scrollUp: Boolean = false,
        content: @Composable () -> Unit,
    ) {
        rule.setContent { PiliTheme { ProvideUiText(AppLanguage.FR, catalog) { content() } } }
        // The middle column of the settings: its last panel starts near the bottom of the screen.
        if (scrollUp) rule.onRoot().performTouchInput { swipe(Offset(960f, 900f), Offset(960f, 500f), durationMillis = 500) }
        rule.waitForIdle()
        rule.onRoot().captureRoboImage("src/test/screenshots/staffswitch/$name.png")
    }

    @Composable
    private fun Scaffold(
        header: HeaderUiState,
        content: @Composable () -> Unit = {
            TablesContent(
                TablesUiState(tables, now = now, signedIn = true, loaded = true),
                TablesCallbacks(),
            )
        },
    ) {
        PosScaffoldContent(
            header = header,
            actions = HeaderActions(),
            fdm = FdmUiState(connected = true),
            onCheckFdm = {},
            training = false,
            clock = "12:30",
            lights = { StatusLights(FdmUiState(connected = true), DeviceLights(FakeProbe()), hubriseVisible = false) },
        ) { content() }
    }

    @Test
    fun activeName() {
        capture("staff_switch_header") { Scaffold(header) }
    }

    @Test
    fun userMenu() {
        val others = listOf(StaffName(BOB, "Bob"), StaffName(CHEN, "Chen"), StaffName("96040400456", "Dominique Lefebvre-Martin"))
        capture("staff_switch_menu") { Scaffold(header.copy(userMenuOpen = true, switchTo = others)) }
    }

    @Test
    fun login() {
        val state =
            LoginUiState(
                users =
                    listOf(
                        user(ANNA, "Anna", UserRole.ADMIN),
                        user(BOB, "Bob", UserRole.CASHIER),
                        user(CHEN, "Chen", UserRole.WAITER),
                    ),
                shifts = listOf(shift(ANNA), shift(BOB, "2026-10-09 09:30:00"), shift(CHEN, "2026-10-09 10:00:00")),
                checks =
                    listOf(
                        StartupCheck(CheckId.Fdm, CheckState.Ok, "check_connected"),
                        StartupCheck(CheckId.Ticket, CheckState.Ok, "check_ready"),
                    ),
                footer = "Chez Pili · T1",
                version = "1.2.3",
                staffSwitch = true,
                ready = setOf(ANNA, BOB, CHEN),
            )
        capture("staff_switch_login") { LoginContent(state, LoginCallbacks()) }
    }

    @Test
    fun settingsPanel() {
        capture("staff_switch_settings", scrollUp = true) {
            Scaffold(header.copy(area = HeaderArea.SETTINGS)) {
                SettingsContent(
                    managerState().copy(info = null, deliveries = emptyList(), rows = emptyList()),
                    SettingsCallbacks(),
                    slots = SettingsSlots(staffSwitch = { StaffSwitchSection(StaffSwitchUiState(enabled = true), onEnabled = {}) }),
                )
            }
        }
    }

    @Test
    fun endOfShiftPin() {
        capture("staff_switch_end_shift") { Scaffold(header.copy(endShiftPinOpen = true)) }
    }
}
