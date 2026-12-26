package dev.nuagemagique.pilipos.feature.order

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.font.FontWeight.Companion.Bold
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import com.github.takahirom.roborazzi.captureRoboImage
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.fdm.FdmUiState
import dev.nuagemagique.pilipos.ui.format.LineAmount
import dev.nuagemagique.pilipos.ui.format.ProductLabelMode
import dev.nuagemagique.pilipos.ui.scaffold.DeviceLights
import dev.nuagemagique.pilipos.ui.scaffold.FakeProbe
import dev.nuagemagique.pilipos.ui.scaffold.HeaderActions
import dev.nuagemagique.pilipos.ui.scaffold.HeaderArea
import dev.nuagemagique.pilipos.ui.scaffold.HeaderUiState
import dev.nuagemagique.pilipos.ui.scaffold.PosScaffoldContent
import dev.nuagemagique.pilipos.ui.scaffold.StatusLights
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliColors
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.MenuItem
import java.time.Instant

/**
 * The order screen beside the open code pad, at 1920 x 1080 dp on a whole menu: the letters carry the categories and the
 * middle has no tabs. The owner's minimums (2026-12-26) are checked on what is drawn, in the three languages: texts of
 * 18 sp and more (letters 24, dishes 20), nothing cut, keys and buttons large enough, readable colours.
 */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
@Suppress("TooManyFunctions")
class PadLettersScreenTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val seen = mutableListOf<String>()
    private var state by mutableStateOf(OrderUiState())
    private var training by mutableStateOf(false)
    private var colors: PiliColors? = null

    private val callbacks =
        OrderCallbacks(
            onCategory = { seen += "view:$it" },
            onItem = { seen += "item:${it.code}" },
            onCodePadToggle = { seen += "pad" },
            onSoldOutMode = { seen += "soldout" },
            onSoldOutList = { seen += "list" },
            onAllergenMode = { seen += "allergens" },
            onSellVoucher = { seen += "voucher" },
        )

    private fun menu(
        language: AppLanguage = AppLanguage.FR,
        view: Long = FAVOURITES_TAB,
        text: String = "",
        open: Boolean = true,
    ): MenuState {
        val demo = DemoMenu(language)
        // Eighteen best sellers of several categories, as the "Favoris" tab holds them.
        val favourites = FAVOURITE_CODES.map { code -> demo.items.first { it.code == code } }
        return MenuState(
            categories = demo.categories,
            selectedCategoryId = view,
            items = if (view == FAVOURITES_TAB) favourites else demo.items.filter { it.categoryId == view },
            favourites = favourites,
            cartQuantities = ORDERED.mapKeys { (code, _) -> demo.items.first { it.code == code }.id },
            language = language,
            loaded = true,
            canSoldOut = true,
            codePad = CodePadState(open = open, text = text, items = demo.items),
        )
    }

    private fun screen(menu: MenuState): OrderUiState {
        val demo = DemoMenu(menu.language)
        val rows =
            ORDERED.entries.mapIndexed { i, (code, quantity) ->
                val dish = demo.items.first { it.code == code }
                CartRow(
                    cartLine(i + 1L, dish.id, dish.name, quantity = quantity, unitPriceCents = dish.priceCents, code = code),
                    LineAmount.Total(dish.priceCents * quantity),
                )
            }
        val total = rows.sumOf { it.line.unitPriceCents * it.line.quantity }
        val cart = OrderCartState(order = order(table = 4, totalCents = total), rows = rows, canPay = true)
        return OrderUiState(signedIn = true, menu = menu, cart = cart)
    }

    private fun show(menu: MenuState) {
        state = screen(menu)
        compose.setContent {
            PiliTheme(training = training) {
                colors = PiliTheme.colors
                CompositionLocalProvider(LocalOrderNow provides { Instant.parse("2026-10-09T10:37:00Z") }) {
                    ProvideUiText(state.menu.language, catalog) {
                        PosScaffoldContent(
                            header =
                                HeaderUiState(
                                    area = HeaderArea.ORDER,
                                    userName = "Alice Dupont",
                                    roleKey = "role_admin",
                                    isManager = true,
                                ),
                            actions = HeaderActions(),
                            fdm = FdmUiState(connected = true),
                            onCheckFdm = {},
                            training = training,
                            clock = "12:30",
                            lights = { StatusLights(FdmUiState(connected = true), DeviceLights(FakeProbe()), hubriseVisible = false) },
                            overlay = {},
                        ) { OrderContent(state, callbacks, OrderCartActions()) }
                    }
                }
            }
        }
        compose.waitForIdle()
        foldCart()
    }

    private fun change(menu: MenuState) {
        state = screen(menu)
        compose.waitForIdle()
    }

    /** Folds the newest line of the cart, which is open at first: the captures show the order alone. */
    private fun foldCart() {
        compose.onNodeWithTag("cart_line_${ORDERED.size}_row").performClick()
        compose.waitForIdle()
    }

    private fun capture(name: String) = compose.onRoot().captureRoboImage("src/test/screenshots/order/pad/$name.png")

    private fun box(tag: String): DpRect = compose.onNodeWithTag(tag, useUnmergedTree = true).getUnclippedBoundsInRoot()

    private fun exists(tag: String) = compose.onAllNodes(hasTestTag(tag), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()

    /** The layouts of every text drawn under [tag]. */
    private fun texts(tag: String): List<TextLayoutResult> {
        val inside = hasAnyAncestor(hasTestTag(tag)) or hasTestTag(tag)
        val matcher = SemanticsMatcher.keyIsDefined(SemanticsActions.GetTextLayoutResult) and inside
        return compose.onAllNodes(matcher, useUnmergedTree = true).fetchSemanticsNodes().flatMap { node ->
            mutableListOf<TextLayoutResult>().also { node.config[SemanticsActions.GetTextLayoutResult].action?.invoke(it) }
        }
    }

    private fun assertWhole(
        where: String,
        layout: TextLayoutResult,
    ) {
        val text = layout.layoutInput.text.text
        assertTrue("$where: « $text » is cut", (0 until layout.lineCount).none(layout::isLineEllipsized))
        val shownEnd = layout.getLineEnd(layout.lineCount - 1, visibleEnd = true)
        assertEquals("$where: « $text » is shown to its end", text.trimEnd().length, shownEnd)
        // One pixel for the rounding of the measures.
        val drawn = layout.multiParagraph
        assertTrue("$where: « $text » is higher than its box", drawn.height <= layout.size.height + 1f)
        val fits = (0 until layout.lineCount).all { inkWidth(layout, it) <= layout.size.width + 1f }
        assertTrue("$where: « $text » is wider than its box", fits)
        // A line never breaks inside a word (a single long word is cut with a hyphen).
        (0 until layout.lineCount - 1).map { layout.getLineEnd(it) }.forEach { end ->
            val last = text[end - 1]
            val whole = last.isWhitespace() || last == '-' || ' ' !in text || !last.isLatin()
            assertTrue("$where: « $text » breaks inside a word", whole)
        }
    }

    /** The width of a line without the blank it ends on. */
    private fun inkWidth(
        layout: TextLayoutResult,
        line: Int,
    ) = layout.getHorizontalPosition(layout.getLineEnd(line, visibleEnd = true), usePrimaryDirection = true) - layout.getLineLeft(line)

    private fun Char.isLatin() = isLetter() && code < LATIN_END

    /** Every text under [tag] is at least [sp] large and whole. */
    private fun assertReadable(
        where: String,
        tag: String,
        sp: Float = 18f,
    ) {
        val found = texts(tag)
        assertTrue("$where: no text in $tag", found.isNotEmpty())
        found.forEach {
            val size = it.layoutInput.style.fontSize.value
            assertTrue("$where: « ${it.layoutInput.text.text} » is $size sp", size >= sp)
            assertWhole(where, it)
        }
    }

    /** Everything to tap under [tag] measures [size] dp at least, both ways, and lies on the screen. */
    private fun assertTouchable(
        where: String,
        tag: String,
        size: Float = 56f,
    ) {
        // The ✕ of the field is a button in it, not a key: 56 dp, checked with the field.
        val nodes = compose.onAllNodes(hasClickAction() and hasAnyAncestor(hasTestTag(tag)) and !hasTestTag("code_key_clear"))
        val count = nodes.fetchSemanticsNodes().size
        assertTrue("$where: nothing to tap in $tag", count > 0)
        repeat(count) {
            val b = nodes[it].getUnclippedBoundsInRoot()
            assertTrue("$where: ${b.width} x ${b.height} in $tag", b.width.value >= size - HALF && b.height.value >= size - HALF)
            assertTrue("$where: out of the screen in $tag", b.left >= 0.dp && b.right <= 1920.dp)
        }
    }

    @Test
    fun theFavouritesAreAtRestWithTheLettersInPlaceOfTheTabs() {
        show(menu())
        capture("favourites")

        assertTrue("no tabs", !exists("order_categories") && !exists("mode_toolbar"))
        compose.onNodeWithTag("tab_favourites").assertIsSelected()
        compose.onNodeWithTag("tab_whole_menu").assertIsNotSelected()
        compose.onNodeWithTag("code_key_A").assertTextContains("Sushi").assertIsNotSelected()
        compose.onNodeWithTag("code_key_E").assertTextContains("California roll")
        assertEquals("no help sentence", "", texts("code_pad_message").single().layoutInput.text.text)
        // Four columns of dishes, and the row reads views on the left, modes on the right.
        assertTrue(box("tab_favourites").right < box("tab_whole_menu").left)
        assertTrue(box("tab_whole_menu").right < box("allergen_mode").left && box("allergen_mode").right < box("soldout_mode").left)
    }

    @Test
    fun aLetterShowsItsDishesAndItsKeyIsTheChosenOne() {
        show(menu(text = "A"))
        capture("letter_a")

        compose.onNodeWithTag("code_key_A").assertIsSelected()
        compose.onNodeWithTag("code_key_B").assertIsNotSelected()
        compose.onNodeWithTag("tab_favourites").assertIsNotSelected()
        compose.onNodeWithTag("tab_whole_menu").assertIsNotSelected()
        // One category: its dishes, no title. All eighteen are on the screen.
        assertTrue(!exists("category_title_4"))
        val dishes = state.menu.codePad.results.orEmpty()
        assertEquals(18, dishes.size)
        dishes.forEach { assertTrue("${it.code} is under the screen", box("menu_item_${it.id}").bottom <= 1080.dp) }
        assertEquals(4, dishes.count { box("menu_item_${it.id}").top == box("menu_item_${dishes[0].id}").top })
    }

    @Test
    fun aLetterOfSeveralCategoriesGivesEachItsTitleInDisplayOrder() {
        val d = menu(text = "D")
        show(d)
        capture("letter_d")

        val titles = listOf("Spring roll", "Boisson", "Dessert").map { fr -> d.categories.first { it.nameFr == fr } }
        val first = d.codePad.results.orEmpty()
        assertTrue("under its title", box("category_title_${titles[0].id}").bottom <= box("menu_item_${first[0].id}").top)
        // The list is long: each title is reached by scrolling, after the dishes of the one before.
        titles.zipWithNext().forEach { (before, title) ->
            val last = first.last { it.categoryId == before.id }
            compose
                .onNode(hasScrollToNodeAction() and hasAnyAncestor(hasTestTag("menu_grid")))
                .performScrollToNode(hasTestTag("category_title_${title.id}"))
            compose.onNodeWithTag("category_title_${title.id}").assertIsDisplayed()
            val end = "menu_item_${last.id}"
            assertTrue("after ${last.name}", !exists(end) || box(end).bottom <= box("category_title_${title.id}").top)
        }
    }

    @Test
    fun theWholeMenuShowsEveryCategoryAndOpensOne() {
        val tiles = menu(view = WHOLE_MENU_TAB)
        show(tiles)
        capture("whole_menu")

        compose.onNodeWithTag("tab_whole_menu").assertIsSelected()
        tiles.categories.forEach { assertTrue("${it.name} is under the screen", box("category_${it.id}").bottom <= 1080.dp) }
        compose.onNodeWithTag("category_4").assertTextContains("Sushi").assertTextContains("A · 18 plats").performClick()
        compose.onNodeWithTag("category_19").assertTextContains("D · 1 plat")
        assertEquals(listOf("view:4"), seen)

        // The dishes of the category under its name; "Toute la carte" goes back to the tiles.
        change(menu(view = 4))
        capture("whole_menu_category")
        compose.onNodeWithTag("category_title_4").assertIsDisplayed()
        compose.onNodeWithTag("tab_whole_menu").assertIsSelected().performClick()
        assertEquals("view:$WHOLE_MENU_TAB", seen.last())
    }

    @Test
    fun aCategoryWithoutACodeKeepsItsTile() {
        val base = menu(view = WHOLE_MENU_TAB)
        val items = base.codePad.items.map { if (it.categoryId == 4L) it.copy(code = null) else it }
        show(base.copy(codePad = base.codePad.copy(items = items)))

        compose.onNodeWithTag("category_4").assertTextContains("18 plats").performClick()
        assertEquals(listOf("view:4"), seen)
    }

    @Test
    fun withThePadClosedTheTabsAreAsBefore() {
        show(menu(open = false))
        capture("closed")

        compose.onNodeWithTag("order_categories").assertIsDisplayed()
        compose.onNodeWithTag("mode_toolbar").assertIsDisplayed()
        compose.onNodeWithTag("tab_favourites").assertIsSelected()
        assertTrue(!exists("pad_toolbar") && !exists("code_pad"))
    }

    @Test
    fun theModesWorkFromTheRowAndTheSoldOutListOpensFromItsMode() {
        val base = menu().copy(giftVouchersEnabled = true)
        show(base)
        listOf("gift_voucher_sell", "allergen_mode", "soldout_mode", "code_pad_toggle").forEach { compose.onNodeWithTag(it).performClick() }
        assertEquals(listOf("voucher", "allergens", "soldout", "pad"), seen)
        assertTrue(!exists("soldout_list_button"))

        change(base.copy(soldOutMode = true, soldOut = listOf(soldOutItem(1, "Maki"))))
        compose.onNodeWithTag("soldout_mode").assertIsSelected()
        compose.onNodeWithTag("soldout_hint").assertIsDisplayed()
        compose.onNodeWithTag("soldout_list_button").assertTextContains("Produits épuisés (1)").performClick()
        assertEquals("list", seen.last())

        change(base.copy(allergenMode = true))
        compose.onNodeWithTag("allergen_hint").assertIsDisplayed()
        // A waiter marks nothing sold out.
        change(base.copy(canSoldOut = false))
        assertTrue(!exists("soldout_mode"))
    }

    @Test
    fun everyDishShowsItsCodeInBothLabelModes() {
        val base = menu(text = "A")
        show(base)
        for (mode in ProductLabelMode.entries) {
            change(base.copy(labelMode = mode))
            base.codePad.results.orEmpty().forEach { assertDish("$mode", it) }
        }
        // Without a code, the name and the price only.
        val plain = base.codePad.items.first { it.code == "A1" }.copy(code = null)
        change(menu().copy(items = listOf(plain)))
        assertEquals(listOf(plain.name, "2,10"), texts("menu_item_${plain.id}").map { it.layoutInput.text.text }.take(2))
    }

    /** Badges, marks and long names together, the worst a tile holds: each text whole, none over another. */
    @Test
    fun nothingCoversTheCodeOrTheNameOfADish() {
        show(menu())
        for (language in AppLanguage.entries) {
            for (mode in ProductLabelMode.entries) {
                val base = menu(language).copy(labelMode = mode)
                val dishes =
                    LONGEST.map { code -> base.codePad.items.first { it.code == code } }.flatMapIndexed { i, dish ->
                        listOf(
                            dish.copy(id = 2000L + i, allergens = ALLERGENS.take(3)),
                            dish.copy(id = 3000L + i, code = "DR12", allergens = ALLERGENS),
                            dish.copy(id = 4000L + i, soldOut = true, allergens = ALLERGENS.take(1)),
                            dish.copy(id = 5000L + i, openPrice = true),
                        )
                    }
                change(base.copy(items = dishes, cartQuantities = dishes.associate { it.id to 12 }))
                dishes.forEach { assertDish("$language $mode", it) }
            }
            capture("dishes_full_${language.name.lowercase()}")
        }
    }

    /** The code (24 sp, bold, figures), the whole name (20 sp) and the price or its mark, clear of every badge. */
    private fun assertDish(
        where: String,
        dish: MenuItem,
    ) {
        val tag = "menu_item_${dish.id}"
        assertReadable(where, tag)
        val code = texts("${tag}_code").single()
        assertEquals(where, dish.code, code.layoutInput.text.text)
        assertTrue("$where: the code is 24 sp and bold", code.layoutInput.style.let { it.fontSize.value >= 24f && it.fontWeight == Bold })
        val name = compose.onNode(hasText(dish.name) and hasAnyAncestor(hasTestTag(tag)), useUnmergedTree = true)
        assertTrue("$where: ${dish.name} >= 20 sp", texts(tag).first { it.layoutInput.text.text == dish.name }.fontSp() >= 20f)
        val nodes =
            compose
                .onAllNodes(
                    SemanticsMatcher.keyIsDefined(SemanticsActions.GetTextLayoutResult) and hasAnyAncestor(hasTestTag(tag)),
                    useUnmergedTree = true,
                ).fetchSemanticsNodes()
                .map { it.boundsInRoot }
        nodes.forEachIndexed { i, a -> nodes.drop(i + 1).forEach { b -> assertTrue("$where: ${dish.name}: $a over $b", !a.overlaps(b)) } }
        val whole = name.getUnclippedBoundsInRoot()
        listOf("${tag}_qty", "${tag}_soldout").filter(::exists).map(::box).forEach {
            assertTrue("$where: ${dish.name}: a badge covers the name", it.top >= whole.bottom)
        }
    }

    private fun TextLayoutResult.fontSp() = layoutInput.style.fontSize.value

    @Test
    fun fiveRowsOfFavouritesAreWholeOnTheScreen() {
        val base = menu()
        show(base)
        val rows = base.items.map { box("menu_item_${it.id}") }.filter { it.bottom <= 1080.dp }.map { it.top }.distinct()
        assertEquals(5, rows.size)
    }

    @Test
    fun theOwnersMinimumsHoldInTheThreeLanguages() {
        show(menu())
        for (language in AppLanguage.entries) {
            val all = menu(language).copy(giftVouchersEnabled = true)
            change(all)
            assertReadable("$language", "pad_toolbar", sp = 20f)
            assertTouchable("$language", "pad_toolbar")
            assertTrue("$language: the row overflows", box("soldout_mode").right <= 1250.dp)
            assertTrue("$language: the two groups overlap", box("tab_whole_menu").right <= box("gift_voucher_sell").left)
            assertReadable("$language", "code_pad")
            assertTouchable("$language", "code_pad", size = 64f)
            assertKeys("$language", all)

            change(menu(language, view = WHOLE_MENU_TAB))
            assertReadable("$language", "category_tiles")
            assertTouchable("$language", "category_tiles")
            all.categories.forEach { category ->
                assertTrue("${category.name} >= 24 sp", texts("category_${category.id}").first().layoutInput.style.fontSize.value >= 24f)
            }
            if (language == AppLanguage.ZH) capture("whole_menu_zh")

            // Every dish of the menu, letter by letter, then by category for those the first screen does not hold.
            all.codePad.letters.forEach { letter ->
                change(menu(language, text = letter))
                assertReadable("$language $letter", "menu_grid")
                assertTouchable("$language $letter", "menu_grid")
                state.menu.codePad.results.orEmpty().filter { exists("menu_item_${it.id}") }.forEach { dish ->
                    val name = texts("menu_item_${dish.id}").first { it.layoutInput.text.text == dish.name }
                    assertTrue("${dish.name} >= 20 sp", name.layoutInput.style.fontSize.value >= 20f)
                }
            }
            if (language == AppLanguage.ZH) capture("letter_zh")

            change(all.copy(codePad = all.codePad.copy(name = "SAU")))
            assertReadable("$language by name", "code_pad")
            assertTouchable("$language by name", "code_pad", size = 64f)
        }
    }

    /** The letter keys: 24 sp, a name on each, 8 dp apart, above the digits, OK on the screen. */
    private fun assertKeys(
        where: String,
        menu: MenuState,
    ) {
        val keys = menu.codePad.letters.map { box("code_key_$it") }
        assertEquals(12, keys.size)
        menu.codePad.letters.forEach { letter ->
            assertTrue("$where: $letter", texts("code_key_$letter").first().layoutInput.style.fontSize.value >= 24f)
            val shown = texts("code_key_${letter}_name").single()
            val category = letterCategories(menu.codePad.items, menu.categories).getValue(letter)
            assertEquals("$where: the whole name", category.name, shown.layoutInput.text.text)
        }
        assertTrue("$where: about 92 dp high, not ${keys[0].height}", keys[0].height.value in 86f..92f)
        assertEquals("$where: 8 dp between keys", 8f, (keys[1].left - keys[0].right).value, HALF)
        assertEquals("$where: 8 dp between rows", 8f, (keys[3].top - keys[0].bottom).value, HALF)
        assertTrue("$where: over the digits", box("code_key_7").top > keys.last().bottom)
        assertTrue("$where: under the search", keys[0].top >= box("code_pad_mode").bottom)
        assertTrue("$where: OK on the screen", box("code_key_ok").bottom <= 1080.dp)
    }

    @Test
    fun aMessageNeverMovesTheKeysAndIsWhole() {
        show(menu())
        val rest = box("code_key_A")
        for (language in AppLanguage.entries) {
            val base = menu(language)
            val longest = base.codePad.items.maxBy { it.name.length }
            val messages =
                listOf(
                    CodeMessage.Match(99, longest),
                    CodeMessage.Added(9, longest),
                    CodeMessage.Counted(longest, 12),
                    CodeMessage.Results(18),
                    CodeMessage.WaitingProduct(12), CodeMessage.Ambiguous("DR12"), CodeMessage.Unknown("DR12"), CodeMessage.NoMultiplier,
                    CodeMessage.SoldOut, CodeMessage.Invalid, CodeMessage.NoResult,
                )
            messages.forEach { message ->
                change(base.copy(codePad = base.codePad.copy(outcome = message)))
                assertEquals("$language $message", rest, box("code_key_A"))
                assertReadable("$language", "code_pad_message")
            }
        }
    }

    @Test
    fun inTrainingTheKeysKeepTheirNames() {
        training = true
        show(menu(text = "G"))
        capture("training")

        assertTrue(exists("code_key_G_name"))
        assertTrue(box("code_key_clear").width >= 56.dp && box("code_key_clear").height >= 56.dp)
        assertReadable("training", "code_pad")
        assertTouchable("training", "code_pad", size = 64f)
        assertTrue(box("code_key_ok").bottom <= 1080.dp)
        assertContrasts()
    }

    @Test
    fun pastTwelveLettersTheKeysAreThePlainOnes() {
        val base = menu()
        val more = base.codePad.items + ('S'..'W').mapIndexed { i, l -> menuItem(900L + i, 1, "Plat $l", code = "${l}1") }
        show(base.copy(codePad = base.codePad.copy(items = more)))

        assertTrue(!exists("code_key_A_name"))
        assertEquals(64f, box("code_key_A").height.value, HALF)
        assertTrue("the letters scroll", box("code_key_A").top >= box("code_pad_mode").bottom)
    }

    @Test
    fun theColoursOfThePadAreReadable() {
        show(menu())
        assertContrasts()
    }

    /** 4.5:1 for each colour of text on what it is written on, the shaded letter keys and the chosen one included. */
    private fun assertContrasts() {
        val c = checkNotNull(colors)
        val pairs =
            listOf(
                "letter key" to (c.textPrimary to lerp(c.bgSurface, c.textPrimary, LETTER_TINT)),
                "letter key, pressed" to (c.textPrimary to lerp(c.bgSurface, c.textPrimary, LETTER_TINT_PRESSED)),
                "chosen" to (c.selectedFg to c.selectedBg),
                "quantity" to (c.textSecondary to c.bgSurface),
                "second name, count, price" to (c.textSecondary to c.bgSecondary),
                "title, message" to (c.textSecondary to c.bgPrimary),
                "dish" to (c.textPrimary to c.bgSecondary),
            )
        pairs.forEach { (what, colors) ->
            val ratio = contrast(colors.first, colors.second)
            assertTrue("$what: $ratio", ratio >= 4.5f)
        }
    }

    private fun contrast(
        a: Color,
        b: Color,
    ): Float {
        val (dark, light) = listOf(a.luminance(), b.luminance()).sorted()
        return (light + 0.05f) / (dark + 0.05f)
    }

    private companion object {
        const val HALF = 0.5f
        const val LATIN_END = 0x250

        /** The longest French name, two of four lines, and a short one. */
        val LONGEST = listOf("K11", "K20", "E20", "A1")
        val ALLERGENS = listOf("gluten", "crustaceans", "eggs", "fish", "peanuts", "soybeans", "milk")

        /** The order of the table: 34,40 EUR. */
        val ORDERED = mapOf("A1" to 2, "E1" to 1, "G14" to 1, "K1" to 2, "DR1" to 1)
        val FAVOURITE_CODES =
            listOf(
                "A1", "B8", "E1", "D1", "K1", "I1", "R5", "E4", "G14", "B2", "A16", "K13", "DR1", "M14", "F1", "H1", "C6", "K37",
            )
    }
}
