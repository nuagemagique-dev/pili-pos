package dev.nuagemagique.pilipos.feature.webshop

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import com.github.takahirom.roborazzi.captureRoboImage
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
import uniffi.pos_ffi.AcceptChoices
import uniffi.pos_ffi.AcceptFrom
import uniffi.pos_ffi.Attention
import uniffi.pos_ffi.ExtraLabel

/**
 * Goldens of the online orders screen at 1920 x 1080 dp: the board, the four channels in French and Chinese,
 * a long order, the actions of the cards, the dialogs, the empty state.
 */
@Suppress("TooManyFunctions")
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class WebshopScreenshotTest {
    @get:Rule
    val rule = createComposeRule()

    private val catalog = I18nTestSupport.catalog()

    private val review = webshopState(1, "pending", resolution = "review", attention = listOf(Attention.UnknownProduct("sku-9")))

    private val orders =
        listOf(
            webshopOrder(
                1,
                createdAt = "2026-10-09T10:21:00Z",
                source = "ubereats",
                customer = "Jules",
                items = listOf(item("Plateau 12 pièces", "12件拼盘", 1), item("Edamame", "毛豆", 2)),
                state = review,
                totalCents = 3_450,
            ),
            webshopOrder(
                2,
                createdAt = "2026-10-09T10:28:00Z",
                number = "4821",
                requested = "2026-10-09T17:30:00Z",
                confirmed = "2026-10-09T17:30:00Z",
                source = "Webshop",
                service = "delivery",
                customer = "Marie Dupont",
                address = listOf("Rue Neuve 5", null, "4000", "Liège"),
                items =
                    listOf(
                        item("Maki thon", "金枪鱼卷", 3, options = listOf(option("sans wasabi"))),
                        item("Soupe miso", "味噌汤", 1, notes = "très chaude"),
                    ),
                totalCents = 4_280,
            ),
            webshopOrder(
                3,
                hubrise = "accepted",
                fiscal = "signed_n",
                source = "deliveroo",
                confirmed = "2026-10-09T10:45:00Z",
                customer = "Pierre",
                items = listOf(item("Sashimi saumon", "三文鱼刺身", 2)),
                totalCents = 2_600,
            ).copy(delayChoices = listOf(4L, 6L, 10L)),
            webshopOrder(
                4,
                hubrise = "in_preparation",
                fiscal = "signed_p",
                source = "Webshop",
                service = "collection",
                confirmed = "2026-10-09T10:40:00Z",
                customer = "Sophie",
                items = listOf(item("Ramen", "拉面", 1)),
                totalCents = 1_850,
                state = webshopState(4, "signed_p", paymentMode = "unpaid"),
            ).copy(delayChoices = listOf(15L, 30L, 45L)),
            webshopOrder(
                5,
                hubrise = "awaiting_collection",
                fiscal = "signed_p",
                source = "Webshop",
                service = "collection",
                confirmed = "2026-10-09T10:35:00Z",
                customer = "Luc",
                items = listOf(item("Gyoza", "饺子", 2)),
                totalCents = 1_200,
                state = webshopState(5, "signed_p", paymentMode = "unpaid"),
            ),
            webshopOrder(
                6,
                hubrise = "in_delivery",
                fiscal = "signed_n",
                source = "Webshop",
                service = "delivery",
                customer = "Anne",
                totalCents = 2_990,
            ),
            webshopOrder(7, hubrise = "cancelled", fiscal = "refund_pending", source = "ubereats", customer = "Omar", totalCents = 2_450),
        )

    /** One order of every channel in each column, with the numbers and the names of real orders. */
    private val channels =
        listOf(
            webshopOrder(
                11,
                createdAt = "2026-10-09T10:20:00Z",
                source = "takeaway",
                service = "delivery",
                number = "GR7K2P",
                customer = "Jean-Baptiste Vandenberghe",
                items =
                    listOf(
                        item("Plateau 12 pièces", "12件拼盘", 1),
                        item("Maki thon", "金枪鱼卷", 3, options = listOf(option("sans wasabi"), option("sauce soja sucrée"))),
                    ),
                notes = "Sonnez deux fois, troisième étage",
                totalCents = 5_840,
                state = webshopState(11, "pending", paymentMode = "prepaid"),
            ),
            webshopOrder(
                12,
                createdAt = "2026-10-09T10:27:00Z",
                source = "Webshop",
                service = "delivery",
                number = "4821",
                customer = "Marie Dupont",
                address = listOf("Rue de l'Exemple 12", "boîte 3", "4000", "Liège"),
                items = listOf(item("Soupe miso", "味噌汤", 2, notes = "très chaude")),
                totalCents = 4_280,
                state = webshopState(12, "pending", paymentMode = "unpaid"),
            ).copy(acceptChoices = AcceptChoices(AcceptFrom.NOW, listOf(30L, 40L, 50L, 60L, 70L, 80L, 90L), proposed = 40L)),
            webshopOrder(
                13,
                hubrise = "accepted",
                fiscal = "signed_n",
                source = "ubereats",
                number = "5F2A9",
                confirmed = "2026-10-09T10:45:00Z",
                customer = "Jules R.",
                items = listOf(item("Sashimi saumon", "三文鱼刺身", 2), item("Edamame", "毛豆", 1)),
                totalCents = 3_450,
            ),
            webshopOrder(
                14,
                hubrise = "in_preparation",
                fiscal = "signed_p",
                source = "Webshop",
                number = "4822",
                confirmed = "2026-10-09T10:25:00Z",
                customer = "Sophie",
                items = listOf(item("Ramen", "拉面", 1)),
                totalCents = 1_850,
                state = webshopState(14, "signed_p", paymentMode = "unpaid"),
            ).copy(delayChoices = listOf(15L, 30L, 45L)),
            webshopOrder(
                15,
                hubrise = "awaiting_collection",
                fiscal = "signed_n",
                source = "deliveroo",
                number = "1024",
                confirmed = "2026-10-09T10:35:00Z",
                customer = "Pierre",
                items = listOf(item("Gyoza", "饺子", 2)),
                totalCents = 1_200,
            ),
            webshopOrder(
                16,
                hubrise = "awaiting_collection",
                fiscal = "signed_p",
                source = "Webshop",
                number = "4819",
                confirmed = "2026-10-09T10:40:00Z",
                customer = "Luc",
                items = listOf(item("Gyoza", "饺子", 2)),
                totalCents = 1_200,
                state = webshopState(16, "signed_p", paymentMode = "unpaid"),
            ),
        )

    /** Twelve items; the ninth has a note, so it stays on the folded card. */
    private val longOrder =
        webshopOrder(
            21,
            createdAt = "2026-10-09T10:28:00Z",
            source = "takeaway",
            number = "GR7K2P",
            requested = "2026-10-09T17:30:00Z",
            confirmed = "2026-10-09T17:30:00Z",
            customer = "Marie Dupont",
            items = List(12) { item("Maki n° ${it + 1}", "卷 ${it + 1}", it % 3 + 1L, notes = if (it == 8) "sans sésame" else null) },
            totalCents = 12_460,
        )

    /** What the till really received: options, a note per item, a long name, an order for later, and the finished ones. */
    private val realOrders =
        listOf(
            realOrder(31, "takeaway", "4821", "new", "pending").copy(
                serviceType = "delivery",
                requestedTime = "2026-10-09T17:30:00Z",
                confirmedTime = "2026-10-09T17:30:00Z",
                customerAddress1 = "Rue de Test 1",
                customerPostalCode = "4000",
                customerCity = "Liège",
            ),
            realOrder(
                32,
                "deliveroo",
                "A1B2C",
                "accepted",
                "signed_n",
            ).copy(confirmedTime = "2026-10-09T11:00:00Z", delayChoices = listOf(4L, 6L, 10L)),
            realOrder(33, "ubereats", "7788", "rejected", "rejected"),
            realOrder(34, "Webshop", "4820", "completed", "signed_n"),
        )

    private fun realOrder(
        id: Long,
        source: String,
        number: String,
        status: String,
        fiscal: String,
    ) = webshopOrder(
        id,
        createdAt = "2026-10-09T10:28:00Z",
        hubrise = status,
        fiscal = fiscal,
        source = source,
        number = number,
        customer = "Essai Pili",
        items =
            listOf(
                item(
                    "Poke bowl Saumon",
                    quantity = 1,
                    options = listOf("Riz vinaigré", "Soja sucrée", "Goma sésame", "Supplément avocat", "Oignons frits").map { option(it) },
                    notes = "Sans oignon SVP",
                ),
                item("Assortiment du chef, sushis, makis et california, 48 pièces", quantity = 12),
            ),
        notes = "ESSAI PILI, ne pas livrer. Couverts pour 2 - Code: 12345. 2e étage",
        totalCents = 13_110,
        state = webshopState(id, fiscal, paymentMode = "prepaid"),
    )

    private val state =
        WebshopUiState(
            orders = orders,
            signedIn = true,
            isManager = true,
            hubriseVisible = true,
            operator = "Alice Dupont",
            now = NOW,
        )

    private val header =
        HeaderUiState(
            area = HeaderArea.WEBSHOP,
            userName = "Alice Dupont",
            roleKey = "role_admin",
            isManager = true,
            hubriseVisible = true,
            pendingOrders = 2,
        )

    private fun capture(
        state: WebshopUiState,
        name: String,
        header: HeaderUiState = this.header,
        language: AppLanguage = AppLanguage.FR,
        act: ComposeTestRule.() -> Unit = {},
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
                        lights = { StatusLights(FdmUiState(connected = true), DeviceLights(FakeProbe()), hubriseVisible = true) },
                        overlay = { WebshopDialogs(state, WebshopCallbacks()) },
                    ) { WebshopContent(state, WebshopCallbacks()) }
                }
            }
        }
        rule.act()
        rule.waitForIdle()
        rule.onRoot().captureRoboImage("src/test/screenshots/webshop/$name.png")
    }

    @Test
    fun board() {
        capture(state, "webshop_board")
    }

    @Test
    fun cardActions() {
        capture(state.copy(busy = setOf(3L), showDone = false), "webshop_card_actions")
    }

    @Test
    fun delay() {
        capture(state.copy(dialog = WebshopDialog.Delay(3L)), "webshop_delay")
    }

    private val withFixes =
        state.copy(
            link = LinkProblem.Down(NOW.minusSeconds(300)),
            orders =
                listOf(
                    webshopOrder(
                        41,
                        source = "deliveroo",
                        number = "A1B2C",
                        customer = "Jules",
                        createdAt = "2026-10-09T10:29:00Z",
                        confirmed = "2026-10-09T10:50:00Z",
                        notes = "Sans oignon SVP",
                        state = webshopState(41, "pending", paymentMode = "prepaid").copy(channelKind = "platform"),
                    ).copy(
                        customerPhone = "+32 2 555 12 34",
                        phoneAccessCode = "7788",
                        extras = listOf(ExtraLabel("Baguettes", "筷子", "Chopsticks")),
                        acceptChoices = AcceptChoices(AcceptFrom.PROMISED, listOf(0L, 4L, 6L, 10L), proposed = 0L),
                    ),
                    webshopOrder(
                        42,
                        hubrise = "accepted",
                        source = "ubereats",
                        number = "7788",
                        confirmed = "2026-10-09T10:10:00Z",
                        state = webshopState(42, "signed_n", paymentMode = "prepaid").copy(channelKind = "platform"),
                    ).copy(canCancel = true, kitchenSlipMissing = true),
                    webshopOrder(43, hubrise = "in_preparation", fiscal = "signed_n", confirmed = "2026-10-09T10:33:00Z"),
                    webshopOrder(
                        44,
                        hubrise = "awaiting_collection",
                        source = "Webshop",
                        number = "4822",
                        confirmed = "2026-10-09T10:50:00Z",
                        totalCents = 3_750,
                        state = webshopState(44, "signed_p", paymentMode = "unpaid"),
                    ).copy(
                        customerPhone = "+32 470 12 34 56",
                        cashTenderedCents = 5_000L,
                        cashChangeCents = 1_250L,
                        delayChoices = listOf(15L),
                        canCancel = true,
                    ),
                ),
        )

    @Test
    fun lateCardsPhonesAndFailures() {
        capture(withFixes, "webshop_fixes_fr")
    }

    @Test
    fun lateCardsPhonesAndFailuresInChinese() {
        capture(withFixes, "webshop_fixes_zh", language = AppLanguage.ZH)
    }

    @Test
    fun cancelReason() {
        capture(withFixes.copy(dialog = WebshopDialog.Cancel(42L, CancelReason.CUSTOMER)), "webshop_cancel")
    }

    @Test
    fun cancelPin() {
        capture(withFixes.copy(dialog = WebshopDialog.Cancel(42L, CancelReason.CUSTOMER, askingPin = true)), "webshop_cancel_pin")
    }

    @Test
    fun cancelByPhone() {
        val new = withFixes.orders.first()
        val accepted = new.copy(hubriseStatus = "accepted", webshop = new.webshop?.copy(fiscalState = "signed_n"))
        capture(withFixes.copy(orders = listOf(accepted), dialog = WebshopDialog.CancelByPhone(41L)), "webshop_cancel_phone")
    }

    private fun captureAlert(
        name: String,
        language: AppLanguage = AppLanguage.FR,
        change: (OnlineAlertState) -> OnlineAlertState = { it },
    ) {
        val order = withFixes.orders.first().copy(answerBy = "2026-10-09T10:32:10Z")
        val alert = change(OnlineAlertState(order = order, more = 2, now = NOW))
        rule.setContent {
            PiliTheme {
                ProvideUiText(language, catalog) {
                    PosScaffoldContent(
                        header = header.copy(area = HeaderArea.TABLES, waitingOrders = 3),
                        actions = HeaderActions(),
                        fdm = FdmUiState(connected = true),
                        onCheckFdm = {},
                        training = false,
                        clock = "12:30",
                        lights = { StatusLights(FdmUiState(connected = true), DeviceLights(FakeProbe()), hubriseVisible = true) },
                        overlay = { OnlineAlert(alert, OnlineAlertCallbacks()) },
                    ) {}
                }
            }
        }
        rule.waitForIdle()
        rule.onRoot().captureRoboImage("src/test/screenshots/webshop/$name.png")
    }

    @Test
    fun alertFrench() = captureAlert("online_alert_fr")

    @Test
    fun alertChinese() = captureAlert("online_alert_zh", AppLanguage.ZH)

    /** An order with a requested time: seven clocks, the widest row the alert draws. */
    private fun planned(state: OnlineAlertState): OnlineAlertState {
        val later = AcceptChoices(AcceptFrom.PROMISED, listOf(0L, 10L, 20L, 30L, 40L, 50L, 60L), proposed = 0L)
        return state.copy(order = state.order?.copy(source = "Webshop", acceptChoices = later, answerBy = null), minutes = 20L)
    }

    @Test
    fun alertOfAPlannedOrder() = captureAlert("online_alert_planned_fr", change = ::planned)

    @Test
    fun alertOfAPlannedOrderInChinese() = captureAlert("online_alert_planned_zh", AppLanguage.ZH, ::planned)

    @Test
    fun alertOfAPlannedOrderInEnglish() = captureAlert("online_alert_planned_en", AppLanguage.EN, ::planned)

    @Test
    fun alertOfAFixedTime() =
        captureAlert("online_alert_fixed") { it.copy(order = it.order?.copy(source = "takeaway", acceptChoices = null)) }

    @Test
    fun alertOfALongOrderKeepsItsButtons() =
        captureAlert("online_alert_long") { it.copy(order = it.order?.copy(items = List(20) { i -> item("Article $i", quantity = 1) })) }

    @Test
    fun alertRefusal() = captureAlert("online_alert_reject") { it.copy(refusing = true, reason = RejectReason.TOO_BUSY) }

    @Test
    fun reprintFrench() {
        capture(state.copy(dialog = WebshopDialog.Reprint(4L)), "webshop_reprint_fr")
    }

    @Test
    fun reprintChinese() {
        capture(state.copy(dialog = WebshopDialog.Reprint(4L)), "webshop_reprint_zh", language = AppLanguage.ZH)
    }

    @Test
    fun reprintEnglish() {
        capture(state.copy(dialog = WebshopDialog.Reprint(4L)), "webshop_reprint_en", language = AppLanguage.EN)
    }

    @Test
    fun rejectConfirmation() {
        capture(state.copy(dialog = WebshopDialog.RejectConfirm(2L, RejectReason.TOO_BUSY)), "webshop_reject")
    }

    @Test
    fun apprenticeBoard() {
        capture(
            state.copy(isManager = false, canTakePayment = false),
            "webshop_apprentice",
            header.copy(userName = "Wendy", roleKey = "role_waiter", isManager = false),
        )
    }

    @Test
    fun empty() {
        capture(WebshopUiState(signedIn = true, hubriseVisible = true, now = NOW), "webshop_empty")
    }

    @Test
    fun channelsFrench() {
        capture(state.copy(orders = channels), "webshop_channels_fr")
    }

    @Test
    fun channelsChinese() {
        capture(state.copy(orders = channels), "webshop_channels_zh", language = AppLanguage.ZH)
    }

    @Test
    fun channelsEnglish() {
        capture(state.copy(orders = channels), "webshop_channels_en", language = AppLanguage.EN)
    }

    @Test
    fun aLongOrderFolded() {
        capture(state.copy(orders = listOf(longOrder)), "webshop_long_order")
    }

    @Test
    fun aLongOrderUnfolded() {
        capture(state.copy(orders = listOf(longOrder)), "webshop_long_order_open") {
            onNodeWithTag("webshop_card_21_items_toggle").performClick()
        }
    }

    @Test
    fun rejectChinese() {
        capture(
            state.copy(orders = channels, dialog = WebshopDialog.RejectConfirm(11L, RejectReason.OUT_OF_STOCK)),
            "webshop_reject_zh",
            language = AppLanguage.ZH,
        )
    }

    @Test
    fun realOrdersAndTheFinishedOnes() {
        capture(state.copy(orders = realOrders, showDone = true), "webshop_real_orders")
    }

    /** Options the customer took out or took twice, on a short line and on one that wraps. */
    private fun captureOptions(
        name: String,
        language: AppLanguage,
    ) {
        val few = listOf(option("Wasabi", "芥末", removed = true), option("Soja sucrée", "甜酱油", quantity = 2))
        val many = few + option("Riz vinaigré", "醋饭") + option("Oignons frits", removed = true) + option("Goma sésame", "芝麻酱")
        val order =
            webshopOrder(
                61,
                source = "deliveroo",
                number = "9915",
                customer = "Essai Pili",
                items =
                    listOf(
                        item("Maki saumon", "三文鱼卷", 2, few),
                        item("Poke bowl Saumon", "夏威夷鱼生饭 三文鱼", 1, many, "Allergie au wasabi"),
                        item("Edamame", "毛豆", 1, listOf(option("Sel", "盐"))),
                    ),
            )
        capture(state.copy(orders = listOf(order)), name, language = language)
    }

    @Test
    fun removedAndDoubleOptionsFrench() {
        captureOptions("webshop_options_fr", AppLanguage.FR)
    }

    @Test
    fun removedAndDoubleOptionsEnglish() {
        captureOptions("webshop_options_en", AppLanguage.EN)
    }

    @Test
    fun removedAndDoubleOptionsChinese() {
        captureOptions("webshop_options_zh", AppLanguage.ZH)
    }

    /** The kitchen column is scrolled down when a more urgent order lands above; the options have Chinese names. */
    private fun captureAbove(
        name: String,
        language: AppLanguage,
    ) {
        val options = listOf(option("Riz vinaigré", "醋饭"), option("Soja sucrée", "甜酱油"), option("Baguettes"))
        val bowl = item("Poke bowl Saumon", "夏威夷鱼生饭 三文鱼", 2, options, "Sans oignon")
        val kitchen =
            List(4) {
                webshopOrder(
                    it + 41L,
                    hubrise = "accepted",
                    fiscal = "signed_n",
                    source = "takeaway",
                    number = "GR7K$it",
                    customer = "Essai Pili",
                    confirmed = "2026-10-09T10:4$it:00Z",
                    items = listOf(bowl, item("Edamame", "毛豆", 1)),
                )
            }
        val urgent = kitchen[0].copy(id = 49, orderNumber = "9915", confirmedTime = "2026-10-09T10:36:00Z")
        var shown by mutableStateOf(state.copy(orders = kitchen))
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
                        lights = { StatusLights(FdmUiState(connected = true), DeviceLights(FakeProbe()), hubriseVisible = true) },
                    ) { WebshopContent(shown, WebshopCallbacks()) }
                }
            }
        }
        rule.onNodeWithTag("webshop_col_kitchen").performTouchInput { swipeUp(startY = 800f, endY = 200f) }
        rule.waitForIdle()
        shown = shown.copy(orders = kitchen + urgent)
        rule.waitForIdle()
        rule.onRoot().captureRoboImage("src/test/screenshots/webshop/$name.png")
    }

    @Test
    fun aMoreUrgentOrderAboveFrench() {
        captureAbove("webshop_above_fr", AppLanguage.FR)
    }

    @Test
    fun aMoreUrgentOrderAboveChinese() {
        captureAbove("webshop_above_zh", AppLanguage.ZH)
    }
}
