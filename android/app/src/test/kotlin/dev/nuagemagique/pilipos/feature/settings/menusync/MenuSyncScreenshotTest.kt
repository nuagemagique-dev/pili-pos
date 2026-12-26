package dev.nuagemagique.pilipos.feature.settings.menusync

import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performScrollTo
import com.github.takahirom.roborazzi.captureRoboImage
import dev.nuagemagique.pilipos.feature.settings.SettingsCallbacks
import dev.nuagemagique.pilipos.feature.settings.SettingsContent
import dev.nuagemagique.pilipos.feature.settings.SettingsGroup
import dev.nuagemagique.pilipos.feature.settings.SettingsSlots
import dev.nuagemagique.pilipos.feature.settings.managerState
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.fdm.FdmUiState
import dev.nuagemagique.pilipos.ui.scaffold.DeviceLights
import dev.nuagemagique.pilipos.ui.scaffold.FakeProbe
import dev.nuagemagique.pilipos.ui.scaffold.HeaderActions
import dev.nuagemagique.pilipos.ui.scaffold.HeaderArea
import dev.nuagemagique.pilipos.ui.scaffold.HeaderUiState
import dev.nuagemagique.pilipos.ui.scaffold.PosScaffoldContent
import dev.nuagemagique.pilipos.ui.scaffold.StatusLights
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * Goldens of the menu sync panel in the third column of the settings screen at 1920 x 1080 dp: up to date with a
 * publish, and offline with two refused changes, in French and in Chinese.
 */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class MenuSyncScreenshotTest {
    @get:Rule
    val rule = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val header = HeaderUiState(area = HeaderArea.SETTINGS, userName = "Alice Dupont", roleKey = "role_admin", isManager = true)

    private fun capture(
        name: String,
        sync: MenuSyncUiState,
        language: AppLanguage = AppLanguage.FR,
    ) {
        rule.setContent {
            PiliTheme {
                ProvideUiText(language, catalog) {
                    PosScaffoldContent(
                        header = header,
                        actions = HeaderActions(),
                        fdm = FdmUiState(connected = true),
                        onCheckFdm = {},
                        training = false,
                        clock = "12:30",
                        lights = { StatusLights(FdmUiState(connected = true), DeviceLights(FakeProbe()), hubriseVisible = false) },
                        overlay = {},
                        content = {
                            SettingsContent(
                                managerState().copy(info = null, deliveries = emptyList(), rows = emptyList()),
                                SettingsCallbacks(),
                                slots = SettingsSlots(menuSync = { MenuSyncSection(sync, MenuSyncCallbacks()) }),
                                initialGroup = SettingsGroup.MENU,
                            )
                        },
                    )
                }
            }
        }
        rule.waitForIdle()
        rule.onNodeWithTag("menu_sync_panel").performScrollTo()
        rule.waitForIdle()
        rule.onRoot().captureRoboImage("src/test/screenshots/settings/$name.png")
    }

    private val offline =
        MenuSyncUiState(
            isManager = true,
            status =
                syncStatus(
                    error = "hubrise_unreachable",
                    errorDetail = "connexion refusée",
                    pending = 2L,
                    refused =
                        listOf(
                            refused(),
                            refused(
                                name = null,
                                field = "price_cents",
                                value = "1250",
                                origin = "pos",
                                outcome = "superseded",
                                reason = null,
                            ),
                        ),
                ),
        )

    @Test
    fun upToDate() {
        capture(
            "menu_sync_ok",
            MenuSyncUiState(
                isManager = true,
                status = syncStatus(publish = publishState("published", publishedAt = "2026-12-12T09:05:00Z")),
            ),
        )
    }

    @Test
    fun offlineWithRefusedChanges() {
        val text = catalog.text("menu_sync_unreachable", AppLanguage.FR, mapOf("detail" to "connexion refusée"))
        capture("menu_sync_offline", offline.copy(errorText = text))
    }

    @Test
    fun offlineWithRefusedChangesInChinese() {
        val text = catalog.text("menu_sync_unreachable", AppLanguage.ZH, mapOf("detail" to "connexion refusée"))
        capture("menu_sync_offline_zh", offline.copy(errorText = text), AppLanguage.ZH)
    }
}
