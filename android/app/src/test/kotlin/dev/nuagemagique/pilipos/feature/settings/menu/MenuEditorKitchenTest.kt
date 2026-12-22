package dev.nuagemagique.pilipos.feature.settings.menu

import android.content.Context
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.feature.settings.SettingsEnv
import dev.nuagemagique.pilipos.feature.settings.admin
import dev.nuagemagique.pilipos.feature.settings.openEngine
import dev.nuagemagique.pilipos.feature.settings.settingsEnv
import dev.nuagemagique.pilipos.feature.settings.settingsFixture
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import io.mockk.coEvery
import io.mockk.coVerify
import io.mockk.slot
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.AllergenEntry
import uniffi.pos_ffi.AllergenNames
import uniffi.pos_ffi.MenuSaved
import uniffi.pos_ffi.SetAllergensInput

/** The 14 allergens in Annex order, named by their code (the screen names them through `allergen_<code>`). */
internal val allergenLegend: List<AllergenEntry> =
    listOf(
        "gluten", "crustaceans", "eggs", "fish", "peanuts", "soybeans", "milk",
        "nuts", "celery", "mustard", "sesame", "sulphites", "lupin", "molluscs",
    ).mapIndexed { i, code -> AllergenEntry(code, i + 1, AllergenNames(code, code, code, code)) }

/**
 * Where lane 4 meets the menu editor (`menu-editor.spec.ts`, "allergens"): the allergen list
 * of a product or an option written with `set_allergens`, by Enregistrer and only when it changed.
 */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
@Suppress("TooManyFunctions")
class MenuEditorKitchenTest {
    @get:Rule
    val tmp = TemporaryFolder()

    @get:Rule
    val compose = createComposeRule()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val catalog = I18nTestSupport.catalog()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private class Rig(
        val env: SettingsEnv,
        val model: MenuEditorViewModel,
    ) {
        val state get() = model.state.value
        val engine get() = env.f.engine
    }

    private suspend fun TestScope.start(): Rig {
        val f = settingsFixture(tmp.root)
        coEvery { f.engine.menuAdminGet() } returns adminMenu(allergens = listOf(makiAllergens))
        coEvery { f.engine.listAllergens() } returns allergenLegend
        val env = settingsEnv(f, context)
        openEngine(env)
        with(env) { loginAs(admin) }
        val model = MenuEditorViewModel(env.entry)
        runCurrent()
        model.load()
        return Rig(env, model)
    }

    // ── Allergens of a product or an option ───────────────────────

    @Test
    fun aDeclaredProductOpensOnItsListAndATapCyclesContainsTracesNothing() =
        runTest {
            val r = start()
            r.model.editProduct(10L)
            val d = r.state.allergenDraft
            assertTrue(d.declared)
            assertEquals(AllergenLevel.CONTAINS, d.levelOf("fish"))
            assertEquals(AllergenLevel.TRACES, d.levelOf("sesame"))
            assertEquals(AllergenLevel.NONE, d.levelOf("milk"))

            r.model.cycleAllergen("milk")
            r.model.cycleAllergen("fish")
            r.model.cycleAllergen("sesame")

            val after = r.state.allergenDraft
            assertEquals(AllergenLevel.CONTAINS, after.levelOf("milk"))
            assertEquals(AllergenLevel.TRACES, after.levelOf("fish"))
            assertEquals(AllergenLevel.NONE, after.levelOf("sesame"))
        }

    @Test
    fun aChangedListIsWrittenAfterTheProductAndTheMenuIsReadAgain() =
        runTest {
            val r = start()
            val sent = slot<SetAllergensInput>()
            coEvery { r.engine.menuSaveProduct(any()) } returns MenuSaved(10L, adminMenu(allergens = listOf(makiAllergens)))
            coEvery { r.engine.setAllergens(capture(sent)) } returns true
            r.model.editProduct(10L)
            r.model.cycleAllergen("milk")

            r.model.save()
            runCurrent()

            assertEquals(ALLERGEN_PRODUCT, sent.captured.entityType)
            assertEquals(10L, sent.captured.entityId)
            assertTrue(sent.captured.declared)
            assertEquals(setOf("fish", "soybeans", "milk"), sent.captured.contains.toSet())
            assertEquals(listOf("sesame"), sent.captured.mayContain)
            coVerify(exactly = 2) { r.engine.menuAdminGet() }
            assertFalse(r.state.busy)
        }

    @Test
    fun anUntouchedListIsNotWritten() =
        runTest {
            val r = start()
            coEvery { r.engine.menuSaveProduct(any()) } returns MenuSaved(10L, adminMenu(allergens = listOf(makiAllergens)))
            r.model.editProduct(10L)

            r.model.save()
            runCurrent()

            coVerify(exactly = 0) { r.engine.setAllergens(any()) }
        }

    @Test
    fun anOptionIsDeclaredWithNoAllergenAsAModifier() =
        runTest {
            val r = start()
            val sent = slot<SetAllergensInput>()
            coEvery { r.engine.menuSaveModifier(any()) } returns MenuSaved(30L, adminMenu(allergens = listOf(makiAllergens)))
            coEvery { r.engine.setAllergens(capture(sent)) } returns true
            r.model.editOption(30L)
            assertFalse(r.state.allergenDraft.declared)

            r.model.toggleAllergensDeclared()
            r.model.save()
            runCurrent()

            assertEquals(SetAllergensInput(ALLERGEN_OPTION, 30L, true, emptyList(), emptyList()), sent.captured)
        }

    @Test
    fun aDeclaredProductGoesBackToNoInformation() =
        runTest {
            val r = start()
            val sent = slot<SetAllergensInput>()
            coEvery { r.engine.menuSaveProduct(any()) } returns MenuSaved(10L, adminMenu(allergens = listOf(makiAllergens)))
            coEvery { r.engine.setAllergens(capture(sent)) } returns true
            r.model.editProduct(10L)

            r.model.toggleAllergensDeclared()
            r.model.save()
            runCurrent()

            assertEquals(SetAllergensInput(ALLERGEN_PRODUCT, 10L, false, emptyList(), emptyList()), sent.captured)
        }

    @Test
    fun theDraftComparesListsWhateverTheOrder() {
        val a = AllergenDraft(true, listOf("fish", "milk"), listOf("sesame"))
        assertTrue(a.sameAs(AllergenDraft(true, listOf("milk", "fish"), listOf("sesame"))))
        assertFalse(a.sameAs(AllergenDraft(true, listOf("fish"), listOf("sesame"))))
        assertTrue(AllergenDraft(false, listOf("fish")).sameAs(AllergenDraft()))
    }

    // ── Screen ────────────────────────────────────────────────────

    private val calls = mutableListOf<String>()

    private fun show(state: MenuEditorUiState) {
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) {
                    MenuEditorContent(
                        state,
                        MenuEditorCallbacks(
                            onAllergen = { calls += "allergen:$it" },
                            onAllergensDeclared = { calls += "declared" },
                        ),
                    )
                }
            }
        }
        compose.waitForIdle()
    }

    private val base =
        MenuEditorUiState(
            isManager = true,
            loaded = true,
            menu = adminMenu(allergens = listOf(makiAllergens)),
            selectedCategoryId = 1L,
            legend = allergenLegend,
        )

    @Test
    fun theProductFormShowsItsAllergensAndTheTapsCallBack() {
        show(base.withForm(formOf(makiProduct)))

        compose.onNodeWithTag("menu_ed_allergen_fish").performScrollTo().assertTextContains("Contient", substring = true)
        compose.onNodeWithTag("menu_ed_allergen_sesame").performScrollTo().assertTextContains("Traces possibles", substring = true)
        compose.onNodeWithTag("menu_ed_allergen_milk").performScrollTo().performClick()
        compose.onNodeWithTag("menu_ed_allergens_declared").performScrollTo().performClick()
        assertEquals(listOf("allergen:milk", "declared"), calls)
    }

    @Test
    fun anUndeclaredEntrySaysThereIsNoInformation() {
        show(base.withForm(formOf(edamameProduct)))

        compose.onNodeWithTag("menu_ed_allergens_unknown").performScrollTo().assertIsDisplayed()
    }

    @Test
    fun aNewProductAsksToBeSavedFirst() {
        show(base.withForm(MenuForm(FormKind.Product, parentId = 1L)))

        compose.onNodeWithTag("menu_ed_allergens_save_first").performScrollTo().assertIsDisplayed()
    }
}
