package dev.nuagemagique.pilipos.feature.order

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertWidthIsAtLeast
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.nuagemagique.pilipos.feature.tables.table
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.fdm.FdmUiState
import dev.nuagemagique.pilipos.ui.format.LineAmount
import dev.nuagemagique.pilipos.ui.scaffold.DeviceLights
import dev.nuagemagique.pilipos.ui.scaffold.FakeProbe
import dev.nuagemagique.pilipos.ui.scaffold.HeaderActions
import dev.nuagemagique.pilipos.ui.scaffold.HeaderArea
import dev.nuagemagique.pilipos.ui.scaffold.HeaderUiState
import dev.nuagemagique.pilipos.ui.scaffold.PosScaffoldContent
import dev.nuagemagique.pilipos.ui.scaffold.StatusLights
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
import uniffi.pos_ffi.AllergenEntry
import uniffi.pos_ffi.AllergenNames
import uniffi.pos_ffi.CartPriceChange
import uniffi.pos_ffi.VatCode
import uniffi.pos_ffi.VatSplitRow
import java.time.Instant

/** Goldens of the order screen at 1920 x 1080 dp: the menu with a cart, the options dialog, the empty state. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
@Suppress("LargeClass") // One image per state of the screen.
class OrderScreenshotTest {
    @get:Rule
    val rule = createComposeRule()

    private val catalog = I18nTestSupport.catalog()

    private val categories =
        listOf(
            category(1, "Sushi", nameZh = "寿司", color = "#E53935"),
            category(2, "Maki", nameZh = "卷", color = "#FB8C00"),
            category(3, "Sashimi", nameZh = "刺身", color = "#FDD835"),
            category(4, "Plats chauds", nameZh = "热菜", color = "#43A047"),
            category(5, "Soupes", nameZh = "汤", color = "#00897B"),
            category(6, "Desserts", nameZh = "甜点", color = "#1E88E5"),
            category(7, "Boissons", nameZh = "饮料", color = "#8E24AA"),
            category(8, "Alcools", nameZh = "酒", color = "#6D4C41"),
            category(9, "Suppléments", nameZh = "加料", color = null),
        )

    private val items =
        listOf(
            menuItem(10, 1, "Nigiri saumon", 480, nameZh = "三文鱼寿司"),
            menuItem(11, 1, "Nigiri thon", 520, nameZh = "金枪鱼寿司"),
            menuItem(12, 1, "Nigiri crevette", 450, nameZh = "虾寿司"),
            menuItem(13, 1, "Nigiri anguille", 620, nameZh = "鳗鱼寿司"),
            menuItem(14, 1, "Gunkan oeufs de saumon", 590, nameZh = "三文鱼籽军舰"),
            menuItem(15, 1, "Nigiri avocat", 400, nameZh = "牛油果寿司"),
            menuItem(16, 1, "Assortiment 8 pièces", 1_650, nameZh = "拼盘八件"),
            menuItem(17, 1, "Assortiment 12 pièces", 2_300, nameZh = "拼盘十二件"),
            menuItem(18, 1, "Supplément libre", 0, openPrice = true),
            menuItem(19, 1, "Sushi du jour", 1_100, nameZh = "今日寿司"),
        )

    private val cart =
        OrderCartState(
            order = order(table = 4, totalCents = 2_680),
            rows =
                listOf(
                    CartRow(cartLine(1, 10, "Nigiri saumon", quantity = 2, nameZh = "三文鱼寿司"), LineAmount.Total(960)),
                    CartRow(cartLine(2, 16, "Assortiment 8 pièces", quantity = 1, nameZh = "拼盘八件"), LineAmount.Total(1_650)),
                    CartRow(cartLine(3, 18, "Supplément libre", quantity = 1, unitPriceCents = 70), LineAmount.Total(70)),
                ),
            canPay = true,
        )

    // The full cart: sent and unsent lines, notes, a line the VAT split leaves out, the manager and the payment right.
    private val fullCart =
        OrderCartState(
            order = order(table = 4, totalCents = 4_920),
            rows =
                listOf(
                    CartRow(
                        cartLine(1, 10, "Nigiri saumon", quantity = 2, nameZh = "三文鱼寿司", modifiersJson = "[\"Sans wasabi\"]"),
                        LineAmount.Total(960),
                    ),
                    CartRow(cartLine(2, 16, "Assortiment 8 pièces", quantity = 1, nameZh = "拼盘八件"), LineAmount.Total(1_650)),
                    CartRow(
                        cartLine(3, 11, "Nigiri thon", quantity = 3, unitPriceCents = 520, nameZh = "金枪鱼寿司", unsent = 3),
                        LineAmount.Total(1_560),
                    ),
                    CartRow(cartLine(4, 18, "Offert", quantity = 1, unitPriceCents = 0, unsent = 1), LineAmount.PerUnit(1, 0)),
                    CartRow(cartLine(5, 19, "Sushi du jour", quantity = 1, unitPriceCents = 750, unsent = 1), LineAmount.Total(750)),
                ),
            canPay = true,
            vatRows = listOf(VatSplitRow(VatCode.B, 12, 4_920, 527)),
            unsentCount = 5,
            canCloseUnpaid = true,
        )

    private val menu =
        MenuState(
            categories = categories,
            selectedCategoryId = 1,
            items = items,
            cartQuantities = mapOf(10L to 2, 16L to 1, 18L to 1),
            loaded = true,
        )

    private val header =
        HeaderUiState(area = HeaderArea.ORDER, userName = "Alice Dupont", roleKey = "role_admin", isManager = true)

    private fun capture(
        state: OrderUiState,
        name: String,
        header: HeaderUiState = this.header,
    ) {
        rule.setContent {
            PiliTheme {
                // A fixed clock: "opened at" shows minutes, which must not change from one run to the next.
                CompositionLocalProvider(LocalOrderNow provides { Instant.parse("2026-10-09T10:37:00Z") }) {
                    ProvideUiText(AppLanguage.FR, catalog) {
                        PosScaffoldContent(
                            header = header,
                            actions = HeaderActions(),
                            fdm = FdmUiState(connected = true),
                            onCheckFdm = {},
                            training = false,
                            clock = "12:30",
                            lights = { StatusLights(FdmUiState(connected = true), DeviceLights(FakeProbe()), hubriseVisible = false) },
                            overlay = { OrderDialogs(state.dialog, OrderCallbacks(), state.menu.soldOut) },
                        ) { OrderContent(state, OrderCallbacks(), OrderCartActions()) }
                    }
                }
            }
        }
        rule.waitForIdle()
        rule.onRoot().captureRoboImage("src/test/screenshots/order/$name.png")
    }

    @Test
    fun menu() {
        capture(OrderUiState(signedIn = true, menu = menu, cart = cart, zWarning = true), "order_menu")
    }

    @Test
    fun favouritesTab() {
        // Products of several categories on one tab: each keeps the colour of its own category.
        val picked =
            listOf(items[0], menuItem(20, 2, "Maki saumon", 650, nameZh = "三文鱼卷"), menuItem(21, 7, "Cola", 300, nameZh = "可乐"), items[6])
        val favourites = menu.copy(selectedCategoryId = FAVOURITES_TAB, items = picked, favourites = picked)
        capture(OrderUiState(signedIn = true, menu = favourites, cart = cart), "order_favourites")
    }

    @Test
    fun modifiers() {
        val sauces =
            group(1, "Sauce", min = 1, max = 1, modifier(100, "Soja"), modifier(101, "Soja sucrée"), modifier(102, "Spicy mayo", 50))
        val extras =
            group(2, "Extras", min = 0, max = 2, modifier(103, "Gingembre", 30), modifier(104, "Wasabi"), modifier(105, "Sésame", 20))
        val dialog = OrderDialog.Modifiers(items[1], listOf(sauces, extras))
        capture(OrderUiState(signedIn = true, menu = menu, cart = cart, dialog = dialog), "order_modifiers")
    }

    private val platter =
        cartLine(
            id = 9,
            menuItemId = 16,
            name = "Plateau Tokyo",
            unitPriceCents = 2_300,
            modifiersJson = """[{"id":7,"name":"Miso","price_cents":0,"quantity":2},{"id":8,"name":"Tofu","price_cents":100}]""",
            unsent = 1,
        )

    // "Modifier" on a line with options, every action of the line on: the dialog opens on what the line has.
    @Test
    fun modifyLine() {
        val row = CartRow(platter, LineAmount.Total(2_300), canOffer = true, canNote = true, canEditOptions = true)
        val open = OrderUiState(signedIn = true, menu = menu, cart = cart.copy(rows = listOf(row)))
        capture(open, "order_line_edit")
    }

    @Test
    fun modifyLineDialog() {
        val soups = group(1, "Soupes", min = 3, max = 3, modifier(7, "Miso"), modifier(8, "Tofu", 100), modifier(9, "Clair"))
        val dialog = OrderDialog.Modifiers(items[6].copy(name = "Plateau Tokyo"), listOf(soups), changes = platter)
        capture(OrderUiState(signedIn = true, menu = menu, cart = cart, dialog = dialog), "order_modifiers_change")
    }

    @Test
    fun cart() {
        capture(OrderUiState(signedIn = true, menu = menu, cart = fullCart), "order_cart")
    }

    @Test
    fun weighing() {
        val bowl = menuItem(70, 1, "Bol malatang", 1990).copy(soldByWeight = true)
        val dialog = OrderDialog.Weighing(bowl, "stabilizing")
        capture(OrderUiState(signedIn = true, menu = menu, cart = fullCart, dialog = dialog), "order_weighing")
    }

    @Test
    fun cartWithAWeighing() {
        val line = cartLine(9, 70, "Bol malatang", unitPriceCents = 1990).copy(weightGrams = 612)
        val rows = fullCart.rows + CartRow(line, LineAmount.Total(1218))
        capture(OrderUiState(signedIn = true, menu = menu, cart = fullCart.copy(rows = rows)), "order_cart_weighed")
    }

    @Test
    fun cartDialogs() {
        val dialog = OrderDialog.CloseUnpaid("Alice Dupont")
        capture(OrderUiState(signedIn = true, menu = menu, cart = fullCart, dialog = dialog), "order_cart_dialogs")
    }

    private val soldOutItems =
        listOf(
            menuItem(11, 1, "Nigiri thon", 520, nameZh = "金枪鱼寿司", soldOut = true, soldOutUntil = "2026-10-09T04:00:00+02:00"),
            menuItem(14, 1, "Gunkan oeufs de saumon", 590, nameZh = "三文鱼籽军舰", soldOut = true),
        )

    private val soldOutMenu =
        menu.copy(
            items = items.map { item -> soldOutItems.firstOrNull { it.id == item.id } ?: item },
            canSoldOut = true,
            soldOut =
                listOf(
                    soldOutItem(11, "Nigiri thon", "2026-10-09T04:00:00+02:00"),
                    soldOutItem(14, "Gunkan oeufs de saumon"),
                ),
        )

    @Test
    fun soldOutMode() {
        capture(
            OrderUiState(signedIn = true, menu = soldOutMenu.copy(soldOutMode = true), cart = cart),
            "order_soldout_mode",
        )
    }

    @Test
    fun soldOutDialog() {
        capture(
            OrderUiState(
                signedIn = true,
                menu = soldOutMenu.copy(soldOutMode = true),
                cart = cart,
                dialog = OrderDialog.SoldOut(soldOutItems[0]),
            ),
            "order_soldout_dialog",
        )
    }

    @Test
    fun soldOutList() {
        capture(
            OrderUiState(signedIn = true, menu = soldOutMenu, cart = cart, dialog = OrderDialog.SoldOutList),
            "order_soldout_list",
        )
    }

    // Gift vouchers on: the "Bon cadeau" button in the strip above the products, and a voucher sold in the cart.
    private val voucherCart =
        OrderCartState(
            order = order(table = 4, totalCents = 4_150),
            rows =
                listOf(
                    CartRow(cartLine(1, 10, "Nigiri saumon", quantity = 2, nameZh = "三文鱼寿司"), LineAmount.Total(960)),
                    CartRow(
                        cartLine(2, 990_001, "Bon cadeau", unitPriceCents = 3_190).copy(departmentId = "GV"),
                        LineAmount.PerUnit(1, 3_190),
                    ),
                ),
            canPay = true,
        )

    @Test
    fun giftVoucher() {
        capture(
            OrderUiState(signedIn = true, menu = menu.copy(giftVouchersEnabled = true), cart = voucherCart),
            "order_gift_voucher",
        )
    }

    @Test
    fun giftVoucherAmountDialog() {
        capture(
            OrderUiState(
                signedIn = true,
                menu = menu.copy(giftVouchersEnabled = true),
                cart = voucherCart,
                dialog = OrderDialog.SellVoucher,
            ),
            "order_gift_voucher_amount",
        )
    }

    @Test
    fun empty() {
        capture(OrderUiState(signedIn = true), "order_empty")
    }

    // Parts already taken at the checkout stay with the order (UX audit P4): the cart says how many.
    @Test
    fun cartWithKeptParts() {
        val rows = fullCart.rows.map { it.copy(line = it.line.copy(unsentQuantity = 0)) }
        capture(
            OrderUiState(signedIn = true, menu = menu, cart = fullCart.copy(rows = rows, unsentCount = 0, heldPartCount = 2)),
            "order_cart_held_parts",
        )
    }

    // Everything sent: PAYER is the Volt primary again and "Envoyer en cuisine" a plain secondary (UX audit C4).
    @Test
    fun cartAllSent() {
        val rows = fullCart.rows.map { it.copy(line = it.line.copy(unsentQuantity = 0)) }
        capture(OrderUiState(signedIn = true, menu = menu, cart = fullCart.copy(rows = rows, unsentCount = 0)), "order_cart_all_sent")
    }

    // The "Plus" menu of the cart header, opened by a manager (UX audit C3).
    @Test
    fun cartMoreMenu() {
        val dialog =
            OrderDialog.CartMore(
                canTransfer = true,
                canDiscount = true,
                orderDiscounted = false,
                canCloseUnpaid = true,
                canRepeat = true,
            )
        capture(
            OrderUiState(signedIn = true, menu = menu, cart = fullCart.copy(canTransfer = true, canDiscount = true), dialog = dialog),
            "order_cart_more",
        )
    }

    // "Remettre une tournée": the drinks as they were, the dishes at zero.
    @Test
    fun round() {
        val sent =
            listOf(
                cartLine(1, 30, "Sapporo 33 cl", quantity = 3, nameZh = "札幌啤酒").copy(vatCode = VatCode.A),
                cartLine(2, 31, "Thé vert", quantity = 2, nameZh = "绿茶").copy(vatCode = VatCode.A),
                cartLine(3, 10, "Nigiri saumon", quantity = 2, nameZh = "三文鱼寿司"),
                cartLine(
                    4,
                    16,
                    "Menu ramen",
                    nameZh = "拉面套餐",
                    modifiersJson = """[{"id":7,"name":"Miso","price_cents":0},{"id":8,"name":"Œuf","price_cents":100}]""",
                ),
            )
        // The green tea is sold out: it stays in the list, marked, without a quantity to pick.
        val rows = roundRows(sent, sent.map { menuItem(it.menuItemId, 1, it.name, soldOut = it.menuItemId == 31L) })
        capture(
            OrderUiState(signedIn = true, menu = menu, cart = fullCart.copy(canRepeat = true), dialog = OrderDialog.Round(rows)),
            "order_round",
        )
    }

    // What the round could not add is in the cart: the categories and the dishes stay free.
    @Test
    fun roundRefused() {
        val refused = listOf("Maki Avocat : épuisé", "Menu ramen : option qui n’existe plus")
        capture(OrderUiState(signedIn = true, menu = menu, cart = fullCart.copy(roundRefused = refused)), "order_round_refused")
    }

    // A long name and its options take the lines they need: nothing is cut.
    @Test
    fun longNames() {
        val line =
            cartLine(
                1,
                16,
                "Menu plateau Assortiment royal de sushi, maki et sashimi pour deux personnes",
                quantity = 2,
                nameZh = "双人豪华拼盘",
                modifiersJson = """["Soupe miso", "Salade de chou", "Sauce soja sucrée", "Sans gingembre"]""",
                kitchenNote = "Sans wasabi, allergie aux fruits à coque",
            )
        val rows = listOf(CartRow(line, LineAmount.Total(9_600))) + fullCart.rows.drop(1)
        capture(OrderUiState(signedIn = true, menu = menu, cart = fullCart.copy(rows = rows)), "order_long_names")
    }

    private val busyTables = setOf(2, 9)

    @Test
    fun coversAndZone() {
        capture(
            OrderUiState(signedIn = true, menu = menu, cart = fullCart.copy(tableLabel = "A-4", covers = 4, canSetCovers = true)),
            "order_covers",
        )
    }

    @Test
    fun coversPad() {
        capture(
            OrderUiState(signedIn = true, menu = menu, cart = fullCart.copy(canSetCovers = true), dialog = OrderDialog.Covers("4")),
            "order_covers_pad",
        )
    }

    @Test
    fun tablePicker() {
        val dialog =
            OrderDialog.TablePicker(
                4,
                "4",
                listOf(1, 2, 3, 6, 7, 9, 10, 12).map {
                    if (it in busyTables) table(it, orderId = 100L + it, lines = 3, totalCents = 2_400L) else table(it)
                },
            )
        capture(OrderUiState(signedIn = true, menu = menu, cart = fullCart.copy(canTransfer = true), dialog = dialog), "order_table_picker")
    }

    @Suppress("LongParameterList")
    private fun half(
        id: Long,
        menuItemId: Long,
        name: String,
        quantity: Int,
        unitPriceCents: Long,
        unsent: Long,
        off: Long,
        net: Long,
    ) = CartRow(
        cartLine(
            id,
            menuItemId,
            name,
            quantity = quantity,
            unitPriceCents = unitPriceCents,
            unsent = unsent,
            discountCents = off,
            priceChanges = listOf(CartPriceChange("TILL-DISCOUNT", "Remise 50 %", "EVENT", off)),
        ),
        LineAmount.Total(net),
    )

    // An order discount of 50 %: every line shows its change row, the total and the VAT are net, the button removes it.
    private val discountedCart =
        OrderCartState(
            order = order(table = 4, totalCents = 2_085),
            rows =
                listOf(
                    half(1, 10, "Nigiri saumon", 2, 480, 0, -480, 480),
                    half(2, 16, "Assortiment 8 pièces", 1, 1_650, 0, -825, 825),
                    half(3, 11, "Nigiri thon", 3, 520, 3, -780, 780),
                ),
            canPay = true,
            vatRows = listOf(VatSplitRow(VatCode.B, 12, 2_085, 223)),
            unsentCount = 3,
            canCloseUnpaid = true,
            canDiscount = true,
            orderDiscounted = true,
        )

    // One offered line (UC229B shape): its change row, "Retirer la remise" on it, "Offrir" on the others.
    private val offeredCart =
        OrderCartState(
            order = order(table = 4, totalCents = 2_610),
            rows =
                listOf(
                    CartRow(cartLine(1, 10, "Nigiri saumon", quantity = 2), LineAmount.Total(960), canOffer = true),
                    CartRow(
                        cartLine(2, 16, "Assortiment 8 pièces", quantity = 1, unitPriceCents = 1_650),
                        LineAmount.Total(1_650),
                        canOffer = true,
                    ),
                    CartRow(
                        cartLine(
                            3,
                            20,
                            "Cola",
                            unitPriceCents = 300,
                            discountCents = -300,
                            priceChanges = listOf(CartPriceChange("TILL-FREE-LINE", "Offert", "LINE", -300)),
                        ),
                        LineAmount.Total(0),
                        canRemoveDiscount = true,
                    ),
                ),
            canPay = true,
            vatRows = listOf(VatSplitRow(VatCode.B, 12, 2_610, 280)),
            canCloseUnpaid = true,
            canDiscount = true,
        )

    @Test
    fun cartWithOrderDiscount() {
        capture(OrderUiState(signedIn = true, menu = menu, cart = discountedCart), "order_cart_discount")
    }

    @Test
    fun cartWithOfferedLine() {
        capture(OrderUiState(signedIn = true, menu = menu, cart = offeredCart), "order_cart_offered")
    }

    @Test
    fun discountDialog() {
        val state =
            OrderUiState(signedIn = true, menu = menu, cart = fullCart.copy(canDiscount = true), dialog = OrderDialog.Discount(null, 4_920))
        rule.setContent {
            PiliTheme {
                CompositionLocalProvider(LocalOrderNow provides { Instant.parse("2026-10-09T10:37:00Z") }) {
                    ProvideUiText(AppLanguage.FR, catalog) {
                        PosScaffoldContent(
                            header = header,
                            actions = HeaderActions(),
                            fdm = FdmUiState(connected = true),
                            onCheckFdm = {},
                            training = false,
                            clock = "12:30",
                            lights = { StatusLights(FdmUiState(connected = true), DeviceLights(FakeProbe()), hubriseVisible = false) },
                            overlay = { OrderDialogs(state.dialog, OrderCallbacks()) },
                        ) { OrderContent(state, OrderCallbacks(), OrderCartActions()) }
                    }
                }
            }
        }
        rule.onNodeWithTag("discount_quick_20").performClick()
        rule.onNodeWithTag("discount_reason_service_issue").performClick()
        rule.waitForIdle()
        rule.onRoot().captureRoboImage("src/test/screenshots/order/order_discount_dialog.png")
    }

    // Two lines with a note: one still to send, one already in the kitchen; "Note" is filled on both.
    private val notedCart =
        fullCart.copy(
            quickNotes = listOf("Sans wasabi", "Sans sésame", "Sans sauce", "Sauce à part", "Bien cuit"),
            rows =
                listOf(
                    CartRow(
                        cartLine(1, 10, "Nigiri saumon", quantity = 2, nameZh = "三文鱼寿司", kitchenNote = "sans wasabi"),
                        LineAmount.Total(960),
                        canNote = true,
                    ),
                    CartRow(
                        cartLine(2, 16, "Assortiment 8 pièces", quantity = 1, nameZh = "拼盘八件"),
                        LineAmount.Total(1_650),
                        canNote = true,
                    ),
                    CartRow(
                        cartLine(
                            3,
                            11,
                            "Nigiri thon",
                            quantity = 3,
                            unitPriceCents = 520,
                            nameZh = "金枪鱼寿司",
                            unsent = 3,
                            kitchenNote = "allergie arachide, sans wasabi",
                        ),
                        LineAmount.Total(1_560),
                        canNote = true,
                    ),
                ),
        )

    @Test
    fun cartWithKitchenNotes() {
        capture(OrderUiState(signedIn = true, menu = menu, cart = notedCart), "order_cart_note")
    }

    @Test
    fun noteDialog() {
        val chips =
            listOf(
                "Sans wasabi",
                "Sans sésame",
                "Sans sauce",
                "Sauce à part",
                "Bien cuit",
                "Épicé",
                "Pas épicé",
                "Sans oignon",
                "À emporter",
            )
        val dialog = OrderDialog.Note(1L, "sans wasabi", true, chips)
        capture(OrderUiState(signedIn = true, menu = menu, cart = notedCart, dialog = dialog), "order_note_dialog")
    }

    // The dense cart (C2): twelve one-row lines, the newest one open under its row with its actions.
    @Test
    fun denseCart() {
        val dishes =
            listOf(
                "Nigiri saumon",
                "Nigiri thon",
                "Maki concombre",
                "California saumon",
                "Edamame",
                "Gyoza",
                "Miso",
                "Tempura crevettes",
                "Yakitori",
                "Mochi",
                "Thé vert",
                "Cola",
            )
        val rows =
            dishes.mapIndexed { i, name ->
                val id = i + 1L
                CartRow(
                    cartLine(
                        id,
                        10 + id,
                        name,
                        quantity = 1 + i % 3,
                        code = "A${i + 1}",
                        unsent = if (i >= 10) 1 else 0,
                        kitchenNote = if (i == 2) "sans sésame, bien cuit, sauce à part" else null,
                    ),
                    LineAmount.Total(480L * (1 + i % 3)),
                    canNote = true,
                )
            }
        capture(OrderUiState(signedIn = true, menu = menu, cart = fullCart.copy(rows = rows, unsentCount = 2)), "order_cart_dense")
    }

    // The Tokyo Sushi Bar till at its tallest: 18 categories (two rows of tabs), the sold-out bar and the 18 letters
    // of its menu codes. The letter keys stay big enough for a finger and OK stays on screen.
    @Test
    fun codePad() {
        val tabs = (1L..18L).map { category(it, "Catégorie $it", color = "#E53935") }
        val coded = "ABCDEGHJKMNPQRSTWZ".mapIndexed { i, l -> menuItem(100L + i, 1, "Produit $l", 500, code = "${l}1") }
        val pad = CodePadState(open = true, items = coded)
        val tall = menu.copy(categories = tabs, codePad = pad, canSoldOut = true)
        capture(OrderUiState(signedIn = true, menu = tall, cart = cart), "order_code_pad")

        rule.onNodeWithTag("code_key_A").assertWidthIsAtLeast(60.dp).assertHeightIsAtLeast(64.dp)
        val ok = rule.onNodeWithTag("code_key_ok").getUnclippedBoundsInRoot()
        assertTrue("OK is below the screen: ${ok.bottom}", ok.bottom <= 1080.dp)
        // Every letter is there without scrolling, whole, above the digits.
        val first = rule.onNodeWithTag("code_key_A").getUnclippedBoundsInRoot()
        val mode = rule.onNodeWithTag("code_pad_mode").getUnclippedBoundsInRoot()
        assertTrue("the letters scroll: ${first.top} under ${mode.bottom}", first.top >= mode.bottom)
    }

    // The categories of the Tokyo Sushi Bar menu, after the "Favoris" tab.
    private val tokyoTabs =
        listOf(
            "Menu plateau" to "拼盘套餐",
            "Menu bento box" to "便当套餐",
            "Menu lunch" to "午市套餐",
            "Sushi" to "寿司",
            "Maki" to "卷寿司",
            "Gunkan" to "军舰寿司",
            "Spring roll" to "春卷",
            "California roll" to "加州卷",
            "Temaki" to "手卷",
            "Masago roll" to "鱼子卷",
            "Spécial roll" to "特色卷",
            "Chirashi" to "散寿司",
            "Sashimi" to "刺身",
            "Poke bowl" to "夏威夷鱼生饭",
            "Tokyo hot" to "东京热食",
            "Accompagnement" to "配菜",
            "Boisson" to "饮品",
        ).mapIndexed { i, (fr, zh) -> category(i + 1L, fr, nameFr = fr, nameZh = zh, color = "#E67E22") }

    /** The text of a tab is all there: not cut with "…", not taller than its tab. */
    private fun assertShownWhole(name: String) {
        val layouts = mutableListOf<TextLayoutResult>()
        rule.onNodeWithText(name, useUnmergedTree = true).performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
        val text = layouts.single()
        assertFalse("$name is cut", (0 until text.lineCount).any(text::isLineEllipsized))
        assertEquals("$name is shown to its end", name.length, text.getLineEnd(text.lineCount - 1, visibleEnd = true))
        assertTrue("$name is taller than its tab: ${text.size.height}", text.size.height <= 55)
    }

    @Test
    fun theCategoryNamesAreWholeWithThePadClosedToo() {
        val tokyo = menu.copy(categories = tokyoTabs, favourites = items)
        capture(OrderUiState(signedIn = true, menu = tokyo, cart = cart), "order_tabs_tokyo")

        tokyoTabs.forEach { assertShownWhole(it.name) }
    }

    // The 12 letters of the Tokyo Sushi Bar codes: four rows of three, on the columns of the digits.
    @Test
    fun codePadTwelveLetters() {
        val coded = "ABCDEFGHIKMR".mapIndexed { i, l -> menuItem(100L + i, 1, "Produit $l", 500, code = "${l}1") }
        val pad = CodePadState(open = true, items = coded)
        val tokyo = menu.copy(categories = tokyoTabs, codePad = pad, canSoldOut = true, favourites = items)
        capture(OrderUiState(signedIn = true, menu = tokyo, cart = cart), "order_code_pad_12")

        tokyoTabs.forEach { assertShownWhole(it.name) }
        assertShownWhole("Favoris")

        fun box(key: String) = rule.onNodeWithTag("code_key_$key").getUnclippedBoundsInRoot()
        assertEquals(box("7").left, box("A").left)
        assertEquals(box("9").right, box("C").right)
        assertEquals("four rows of three", box("K").top - box("G").top, box("D").top - box("A").top)
        assertTrue("a wider gap before the digits", box("7").top - box("K").bottom > box("D").top - box("A").bottom)
        assertTrue("the letters scroll", box("A").top >= rule.onNodeWithTag("code_pad_mode").getUnclippedBoundsInRoot().bottom)
        assertTrue("OK is below the screen", box("ok").bottom <= 1080.dp)
    }

    @Test
    fun theLettersTakeMoreColumnsPastTwelve() {
        assertEquals(listOf(3, 3, 4, 4, 5, 5, 5), listOf(1, 12, 13, 16, 17, 20, 26).map(::letterColumns))
    }

    // "Chercher par nom": the alphabet takes the place of the letters and digits, OK stays where it was.
    @Test
    fun codePadByName() {
        val pad = CodePadState(open = true, name = "sau", items = items)
        capture(OrderUiState(signedIn = true, menu = menu.copy(codePad = pad, canSoldOut = true), cart = cart), "order_code_pad_name")
    }

    // UX audit C6: a typed code filters the grid to a row or two beside the pad.
    @Test
    fun codePadTyped() {
        val coded = "ABCDEGHJKMNPQRSTWZ".mapIndexed { i, l -> menuItem(100L + i, 1, "Produit $l", 500, code = "${l}1") }
        val pad = CodePadState(open = true, text = "a", items = coded)
        capture(OrderUiState(signedIn = true, menu = menu.copy(codePad = pad, canSoldOut = true), cart = cart), "order_code_pad_typed")
    }

    // UX audit C1: the allergen mode shows its hint on the toolbar row and its legend in a strip under it.
    @Test
    fun allergenMode() {
        val codes =
            listOf(
                "gluten", "crustaceans", "eggs", "fish", "peanuts", "soybeans", "milk",
                "nuts", "celery", "mustard", "sesame", "sulphites", "lupin", "molluscs",
            )
        val legend = codes.mapIndexed { i, code -> AllergenEntry(code, i + 1, AllergenNames(code, code, code, code)) }
        capture(
            OrderUiState(
                signedIn = true,
                menu = menu.copy(allergenMode = true, allergenLegend = legend, canSoldOut = true, giftVouchersEnabled = true),
                cart = cart,
            ),
            "order_allergen_mode",
        )
    }
}
