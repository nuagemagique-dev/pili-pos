package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertContentDescriptionEquals
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.assertWidthIsAtLeast
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.format.LineAmount
import dev.nuagemagique.pilipos.ui.format.ProductLabelMode
import dev.nuagemagique.pilipos.ui.state.LineAdd
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** One cart line (`OrderLineItem.vue`): quantity steps, removal, names, notes and the engine amount. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
@Suppress("TooManyFunctions")
class OrderLineItemTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val seen = mutableListOf<String>()

    private fun text(key: String) = catalog.text(key, AppLanguage.FR)

    private val actions =
        OrderCartActions(
            onIncrement = { seen += "plus:$it" },
            onDecrement = { seen += "minus:$it" },
            onRemove = { seen += "remove:$it" },
            onQuickNote = { id, chip -> seen += "chip:$id:$chip" },
        )

    /** The line is shown open (selected) by default: its actions are then under it. */
    @Suppress("LongParameterList")
    private fun show(
        row: CartRow,
        pending: Boolean = false,
        language: AppLanguage = AppLanguage.FR,
        mode: ProductLabelMode = ProductLabelMode.NAME,
        selected: Boolean = true,
        dineIn: Boolean = false,
        maxWidth: Dp = Dp.Unspecified,
    ) {
        val state =
            OrderCartState(
                order = if (dineIn) order() else null,
                rows = listOf(row),
                quickNotes = listOf("Sans wasabi", "Bien cuit"),
                language = language,
                labelMode = mode,
            )
        compose.setContent {
            PiliTheme {
                ProvideUiText(language, catalog) {
                    Column(Modifier.widthIn(max = maxWidth)) {
                        OrderLineItem(
                            row,
                            state,
                            actions,
                            pending,
                            selected = selected,
                            onSelect = { seen += "select:${row.line.id}" },
                        )
                    }
                }
            }
        }
        compose.waitForIdle()
    }

    private fun row(
        quantity: Int,
        amount: LineAmount? = LineAmount.Total(1_300),
        notes: String? = null,
        nameZh: String? = "三文鱼卷",
        code: String? = null,
    ) = CartRow(cartLine(1, 10, "Maki saumon", quantity = quantity, nameZh = nameZh, modifiersJson = notes, code = code), amount)

    private val picked = """[{"id":30,"name":"Salade mix","price_cents":0},{"id":33,"name":"Goma sésame","price_cents":0,"quantity":2}]"""

    @Test
    fun theChineseNameOfADishHasNoOptionsSoTheyShowUnderIt() {
        val line = row(1, notes = picked)
        show(line.copy(line = line.line.copy(name = "Maki saumon (Salade mix, 2x Goma sésame)")), language = AppLanguage.ZH)

        compose.onNodeWithTag("cart_line_1_options", useUnmergedTree = true).assertTextEquals("Salade mix · 2 × Goma sésame")
    }

    @Test
    fun optionsThatAreInTheNameAreNotSaidTwice() {
        val line = row(1, notes = picked)
        show(line.copy(line = line.line.copy(name = "Maki saumon (Salade mix, 2x Goma sésame)")))

        compose.onNodeWithTag("cart_line_1_options", useUnmergedTree = true).assertDoesNotExist()
    }

    @Test
    fun anAddThatReachesTheLineFlashesItFor200MsAndNoOtherLine() {
        val line = row(2)
        compose.mainClock.autoAdvance = false
        val state = OrderCartState(rows = listOf(line), lastAdd = LineAdd(seq = 4, lineId = 1, itemId = 10, units = 1))
        val other = OrderCartState(rows = listOf(line), lastAdd = LineAdd(seq = 4, lineId = 77, itemId = 10, units = 1))
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) {
                    Column {
                        OrderLineItem(line, state, actions, pending = false)
                        OrderLineItem(line.copy(line = line.line.copy(id = 2)), other, actions, pending = false)
                    }
                }
            }
        }
        compose.mainClock.advanceTimeBy(50)
        compose.onNodeWithTag("cart_line_1_flash").assertExists()
        compose.onNodeWithTag("cart_line_2_flash").assertDoesNotExist()

        compose.mainClock.advanceTimeBy(400)
        compose.onNodeWithTag("cart_line_1_flash").assertDoesNotExist()
    }

    @Test
    fun aWeighedLineShowsItsWeightAndPricePerKiloAndCannotBeStepped() {
        val line = cartLine(1, 10, "Bol malatang", unitPriceCents = 1_990).copy(weightGrams = 612)
        show(CartRow(line, LineAmount.Total(1_218)))

        compose.onNodeWithTag("cart_line_1_weight").assertTextEquals("0,612 kg")
        compose.onNodeWithTag("cart_line_1_per_kilo").assertTextEquals("19,90 €/kg")
        compose.onAllNodesWithTag("cart_line_1_plus").assertCountEquals(0)
        compose.onAllNodesWithTag("cart_line_1_minus").assertCountEquals(0)
    }

    private fun noted(
        note: String?,
        unsent: Long = 2,
    ) = CartRow(cartLine(1, 10, "Maki saumon", quantity = 2, unsent = unsent, kitchenNote = note), null, canNote = true)

    @Test
    fun theQuickNotesOfTheLineAreOneTapAwayAndTheOnesItHasAreMarked() {
        show(noted("sans wasabi"), language = AppLanguage.ZH)

        compose.onNodeWithTag("cart_line_1_quick_0").assertTextEquals("不要芥末").assertIsSelected().performClick()
        compose.onNodeWithTag("cart_line_1_quick_1").assertIsNotSelected().performClick()

        assertEquals(listOf("chip:1:Sans wasabi", "chip:1:Bien cuit"), seen)
    }

    @Test
    fun aQuickNoteThatDoesNotFitIsOff() {
        show(noted("x".repeat(NOTE_MAX)))

        compose.onNodeWithTag("cart_line_1_quick_1").assertIsNotEnabled()
    }

    @Test
    fun aLineTheKitchenHasKeepsTheNoteDialogOnly() {
        show(noted(null, unsent = 1))

        compose.onNodeWithTag("cart_line_1_quick_0").assertDoesNotExist()
        compose.onNodeWithTag("cart_line_1_note").assertExists()
    }

    @Test
    fun thePlusAddsOneThroughTheCallbackWithTheLineId() {
        show(row(2))

        compose.onNodeWithTag("cart_line_1_plus").performClick()

        assertEquals(listOf("plus:1"), seen)
    }

    @Test
    fun theMinusRemovesOneAboveOne() {
        show(row(2))

        compose.onNodeWithTag("cart_line_1_minus").assertIsEnabled()
        compose.onNodeWithTag("cart_line_1_minus").performClick()

        assertEquals(listOf("minus:1"), seen)
    }

    @Test
    fun theMinusStopsAtOneAndNothingIsSent() {
        show(row(1))

        compose.onNodeWithTag("cart_line_1_minus").assertIsNotEnabled()
        compose.onNodeWithTag("cart_line_1_minus").performClick()

        assertEquals(emptyList<String>(), seen)
        compose.onNodeWithTag("cart_line_1_qty").assertTextEquals("1")
    }

    @Test
    fun theStepperKeysAreTenMillimetresAndDeleteStandsApartFromTheOtherActions() {
        show(row(2).copy(canNote = true, canOffer = true))

        // 56 dp is 10 mm on the D3 PRO (UX review 2026-12-18 sections 0 and 6.1).
        listOf("cart_line_1_minus", "cart_line_1_plus", "cart_line_1_remove", "cart_line_1_note").forEach {
            compose.onNodeWithTag(it).assertHeightIsAtLeast(56.dp)
        }
        compose.onNodeWithTag("cart_line_1_minus").assertWidthIsAtLeast(56.dp)
        // "Supprimer" keeps at least 16 dp from the action before it (section 6.2).
        val note = compose.onNodeWithTag("cart_line_1_offer").getUnclippedBoundsInRoot()
        val remove = compose.onNodeWithTag("cart_line_1_remove").getUnclippedBoundsInRoot()
        assertTrue("delete is 16 dp or more away", remove.left - note.right >= 16.dp || remove.top >= note.bottom)
    }

    @Test
    fun theDeleteControlRemovesTheLineAtAnyQuantity() {
        show(row(1))
        compose.onNodeWithTag("cart_line_1_remove").performClick()

        assertEquals(listOf("remove:1"), seen)
    }

    @Test
    fun theDeleteControlAlsoRemovesALineWithSeveralUnits() {
        show(row(5))
        compose.onNodeWithTag("cart_line_1_remove").performClick()

        assertEquals(listOf("remove:1"), seen)
    }

    @Test
    fun theLineShowsTheNameTheQuantityAndTheEngineAmount() {
        show(row(2))

        compose.onNodeWithTag("cart_line_1_name").assertTextEquals("Maki saumon")
        compose.onNodeWithTag("cart_line_1_sub").assertDoesNotExist()
        compose.onNodeWithTag("cart_line_1_lead").assertTextEquals("2×")
        compose.onNodeWithTag("cart_line_1_qty").assertTextEquals("2")
        compose.onNodeWithTag("cart_line_1_amount").assertTextEquals("13,00 €")
    }

    @Test
    fun aLineTheVatSplitLeavesOutShowsQuantityAndUnitPriceAsText() {
        show(row(3, amount = LineAmount.PerUnit(3, 250)))

        compose.onNodeWithTag("cart_line_1_amount").assertTextEquals("3 × 2,50 €")
    }

    @Test
    fun aLineWithoutAnAmountYetShowsNoAmount() {
        show(row(1, amount = null))

        compose.onNodeWithTag("cart_line_1_amount").assertTextEquals("")
    }

    @Test
    fun inChineseTheChineseNameLeads() {
        show(row(1), language = AppLanguage.ZH)

        compose.onNodeWithTag("cart_line_1_name").assertTextEquals("三文鱼卷")
    }

    @Test
    fun inCodeModeTheMenuCodeLeadsAndTheNameFollows() {
        show(row(1, code = "M10"), mode = ProductLabelMode.CODE)

        compose.onNodeWithTag("cart_line_1_code").assertTextEquals("M10")
        compose.onNodeWithTag("cart_line_1_name").assertTextEquals("Maki saumon")
    }

    @Test
    fun theCategoryOfTheProductLeadsTheLineUnderTheName() {
        val line = cartLine(1, 10, "Tartare saumon cheese", code = "C5").copy(categoryFr = "California roll", categoryZh = "加州卷")
        show(CartRow(line, LineAmount.Total(1_300)), mode = ProductLabelMode.CODE)

        compose.onNodeWithTag("cart_line_1_code").assertTextEquals("C5")
        compose.onNodeWithTag("cart_line_1_name").assertTextEquals("Tartare saumon cheese")
        compose.onNodeWithTag("cart_line_1_sub").assertTextEquals("California roll")
    }

    @Test
    fun byNameTheCategoryAloneGoesUnderTheNameInTheUiLanguage() {
        val line = cartLine(1, 10, "Saumon", nameZh = "三文鱼").copy(categoryFr = "Sashimi", categoryZh = "刺身")
        show(CartRow(line, LineAmount.Total(1_300)), language = AppLanguage.ZH)

        compose.onNodeWithTag("cart_line_1_name").assertTextEquals("三文鱼")
        compose.onNodeWithTag("cart_line_1_sub").assertTextEquals("刺身")
    }

    @Test
    fun aNameThatAlreadyStartsWithItsCategoryDoesNotRepeatIt() {
        val line = cartLine(1, 10, "Sushi Saumon", code = "A1").copy(categoryFr = "Sushi", categoryZh = "寿司")
        show(CartRow(line, LineAmount.Total(210)))

        compose.onNodeWithTag("cart_line_1_name").assertTextEquals("Sushi Saumon")
        compose.onAllNodesWithTag("cart_line_1_sub").assertCountEquals(0)
    }

    @Test
    fun aLineWithoutCategoryOrCodeHasNoLineUnderTheName() {
        show(row(1))

        compose.onAllNodesWithTag("cart_line_1_sub").assertCountEquals(0)
    }

    @Test
    fun theNotesOfTheOptionsAreShownJoinedByADot() {
        show(row(1, notes = """["Sans sésame","Sauce soja"]"""))

        compose.onNodeWithTag("cart_line_1_options").assertTextEquals("Sans sésame · Sauce soja")
    }

    @Test
    fun aLineWithoutNotesShowsNoNotesLine() {
        show(row(1, notes = "[]"))

        compose.onNodeWithTag("cart_line_1").assertIsDisplayed()
        compose.onNodeWithTag("cart_line_1_options").assertDoesNotExist()
    }

    @Test
    fun theRowIsAtLeast56DpHighAndATapSelectsOrFoldsTheLine() {
        show(row(2), selected = false)

        compose.onNodeWithTag("cart_line_1_row").assertHeightIsAtLeast(56.dp)
        compose.onNodeWithTag("cart_line_1_row").performClick()

        assertEquals(listOf("select:1"), seen)
    }

    @Test
    fun aFoldedLineShowsNoActionsAndNoDetail() {
        show(row(2), selected = false)

        for (tag in listOf("detail", "plus", "minus", "qty", "note", "offer", "remove")) {
            compose.onAllNodesWithTag("cart_line_1_$tag").assertCountEquals(0)
        }
        compose.onNodeWithTag("cart_line_1_lead").assertTextEquals("2×")
        compose.onNodeWithTag("cart_line_1_amount").assertTextEquals("13,00 €")
    }

    @Test
    fun theSelectedLineOpensItsActionsUnderTheRowWithTargetsOf48Dp() {
        show(row(2))

        compose.onNodeWithTag("cart_line_1_detail").assertIsDisplayed()
        for (tag in listOf("plus", "minus", "remove")) {
            compose.onNodeWithTag("cart_line_1_$tag").assertHeightIsAtLeast(48.dp).assertWidthIsAtLeast(48.dp)
        }
    }

    @Test
    fun aDineInLineShowsACheckOnceSentAndAnAmberDotWhileNot() {
        show(row(1), dineIn = true)
        compose.onNodeWithTag("cart_line_1_state").assertContentDescriptionEquals(text("line_state_sent"))
    }

    @Test
    fun aPendingDineInLineSaysItIsNotSentYet() {
        show(row(1), pending = true, dineIn = true)
        compose.onNodeWithTag("cart_line_1_state").assertContentDescriptionEquals(text("line_state_pending"))
    }

    @Test
    fun aTakeawayLineHasNoKitchenMark() {
        show(row(1))
        compose
            .onNodeWithTag("cart_line_1_state")
            .assert(SemanticsMatcher.keyNotDefined(SemanticsProperties.ContentDescription))
    }

    @Test
    fun theOpenLineSaysItsOptionsAndItsNoteOnce() {
        val line = cartLine(1, 10, "Maki saumon", kitchenNote = "sans wasabi", modifiersJson = """["Sans sésame","Sauce soja"]""")
        show(CartRow(line, LineAmount.Total(1_300)))

        compose.onAllNodesWithText("Sans sésame · Sauce soja").assertCountEquals(1)
        compose.onAllNodesWithText("sans wasabi").assertCountEquals(1)
    }

    @Test
    fun longOptionsAndALongNoteAreWholeInTheRow() {
        val options = (1..14).map { "Supplément garniture numéro $it" }
        val note = "sans wasabi, bien cuit, sauce à part, couper en huit, merci"
        val json = options.joinToString(",", "[", "]") { "\"$it\"" }
        val line = cartLine(1, 10, "Maki saumon", kitchenNote = note, modifiersJson = json)
        show(CartRow(line, LineAmount.Total(1_300)), maxWidth = 480.dp)

        assertWhole("cart_line_1_options", options.joinToString(" · "))
        assertWhole("cart_line_1_kitchen_note", note)
    }

    /** The text is all there, on as many lines as it needs, and no line is cut. */
    private fun assertWhole(
        tag: String,
        text: String,
    ) {
        val node = compose.onNodeWithTag(tag).assertTextEquals(text)
        val layouts = mutableListOf<TextLayoutResult>()
        node.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
        val layout = layouts.single()
        assertFalse("$tag is cut", layout.hasVisualOverflow)
        assertFalse("$tag ends with an ellipsis", (0 until layout.lineCount).any(layout::isLineEllipsized))
        assertEquals(text.length, layout.getLineEnd(layout.lineCount - 1))
    }

    @Test
    fun aPendingLineIsStillAFullLine() {
        show(row(2), pending = true)

        compose.onNodeWithTag("cart_line_1_name").assertTextContains("Maki saumon")
    }

    @Test
    fun notesAreAStringAListOfStringsOrNothing() {
        assertEquals("", lineNotes(null))
        assertEquals("", lineNotes(""))
        assertEquals("", lineNotes("[]"))
        assertEquals("Sans sésame", lineNotes("\"Sans sésame\""))
        assertEquals("a · c", lineNotes("[\"a\", 3, \"c\"]"))
        assertEquals("", lineNotes("{\"a\":1}"))
        assertEquals("", lineNotes("42"))
        assertEquals("pas du json {", lineNotes("pas du json {"))
    }
}
