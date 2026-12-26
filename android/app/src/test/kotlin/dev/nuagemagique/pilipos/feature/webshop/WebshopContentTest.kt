package dev.nuagemagique.pilipos.feature.webshop

import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertContentDescriptionEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.AcceptChoices
import uniffi.pos_ffi.AcceptFrom
import uniffi.pos_ffi.Attention
import uniffi.pos_ffi.ExtraLabel
import uniffi.pos_ffi.WebshopOrderSummary

@Suppress("LargeClass", "TooManyFunctions")
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class WebshopContentTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val tapped = mutableListOf<String>()

    private val callbacks =
        WebshopCallbacks(
            onPrimary = { tapped += "primary:${it.id}" },
            onReject = { tapped += "reject:${it.id}" },
            onResync = { tapped += "resync:${it.id}" },
            onCollectCard = { tapped += "card:${it.id}" },
            onDelay = { tapped += "delay:${it.id}" },
            onReprint = { tapped += "reprint:${it.id}" },
            onPrintKitchen = { tapped += "kitchen" },
            onPrintCustomer = { tapped += "customer" },
            onToggleDone = { tapped += "done" },
            onBoardMoved = { tapped += "moved" },
            onPickRejectReason = { tapped += "reason:${it.name}" },
            onConfirmReject = { tapped += "confirm-reject" },
            onConfirmRefund = { tapped += "confirm-refund" },
            onDelayMinutes = { tapped += "minutes:$it" },
            onDismissDialog = { tapped += "dismiss" },
            onPickMinutes = { order, minutes -> tapped += "pick:${order.id}:$minutes" },
            onPrintMissing = { tapped += "missing:${it.id}" },
            onCancel = { tapped += "cancel:${it.id}" },
            onPickCancelReason = { tapped += "cancel-reason:${it.name}" },
            onConfirmCancel = { tapped += "confirm-cancel" },
            onCancelPin = { tapped += "pin:$it" },
            onCancelDone = { tapped += "cancel-done" },
        )

    private val review = webshopState(1, "pending", resolution = "review", attention = listOf(Attention.NoItems))

    private val orders =
        listOf(
            webshopOrder(1, createdAt = "2026-10-09T10:22:00Z", state = review),
            webshopOrder(
                2,
                hubrise = "new",
                source = "Webshop",
                service = "delivery",
                createdAt = "2026-10-09T10:28:00Z",
                number = "4821",
                requested = "2026-10-09T17:30:00Z",
                customer = "Marie Dupont",
                notes = "Sonnez deux fois",
                address = listOf("Rue Neuve 5", null, "4000", "Liège"),
                items = listOf(item("Maki thon", "金枪鱼卷", 3, options = listOf(option("sans wasabi")), notes = "bien froid")),
                totalCents = 123_456,
            ),
            webshopOrder(3, hubrise = "accepted", fiscal = "signed_n", confirmed = "2026-10-09T10:45:00Z")
                .copy(delayChoices = listOf(15L, 30L, 45L)),
            webshopOrder(
                4,
                hubrise = "awaiting_collection",
                fiscal = "signed_p",
                confirmed = "2026-10-09T10:40:00Z",
                totalCents = 1_850,
                state = webshopState(4, "signed_p", paymentMode = "unpaid"),
            ),
            webshopOrder(5, hubrise = "in_delivery", fiscal = "signed_n", source = "Webshop", service = "delivery"),
            webshopOrder(6, hubrise = "completed", fiscal = "signed_n"),
            webshopOrder(7, hubrise = "cancelled", fiscal = "refund_pending", totalCents = 2_450),
        )

    private val base =
        WebshopUiState(
            orders = orders,
            signedIn = true,
            isManager = true,
            hubriseVisible = true,
            operator = "Alice",
            now = NOW,
        )

    private fun show(
        state: WebshopUiState,
        language: AppLanguage = AppLanguage.FR,
    ) {
        compose.setContent {
            PiliTheme {
                ProvideUiText(language, catalog) {
                    Box {
                        WebshopContent(state, callbacks)
                        WebshopDialogs(state, callbacks)
                    }
                }
            }
        }
        compose.waitForIdle()
    }

    private fun text(tag: String) = compose.onNodeWithTag(tag)

    // ── Empty states ──────────────────────────────────────────────

    @Test
    fun withoutAUserTheScreenIsEmptyAndHasNoBoard() {
        show(WebshopUiState(signedIn = false, now = NOW))

        compose.onNodeWithTag("webshop_empty").assertIsDisplayed()
        compose.onNodeWithTag("webshop_board").assertDoesNotExist()
    }

    @Test
    fun whileHubriseIsOffTheScreenSaysSo() {
        show(base.copy(hubriseVisible = false))

        compose.onNodeWithTag("webshop_off").assertIsDisplayed()
        compose.onNodeWithTag("webshop_board").assertDoesNotExist()
    }

    @Test
    fun anEmptyBoardShowsOneMessageAndKeepsItsColumnHeads() {
        show(base.copy(orders = emptyList()))

        text("webshop_board_empty").assertTextEquals("Aucune commande à afficher.")
        listOf("new", "kitchen", "ready").forEach {
            compose.onNodeWithTag("webshop_col_${it}_empty").assertDoesNotExist()
            text("webshop_col_${it}_count").assertTextEquals("0")
        }
        compose.onNodeWithTag("webshop_done_toggle").performClick()
        assertEquals(listOf("done"), tapped)
    }

    @Test
    fun anEmptyColumnBesideAnotherWithOrdersSaysSo() {
        show(base.copy(orders = orders.filter { it.id == 3L }))

        compose.onNodeWithTag("webshop_board_empty").assertDoesNotExist()
        compose.onNodeWithTag("webshop_col_new_empty").assertIsDisplayed()
        compose.onNodeWithTag("webshop_col_kitchen_empty").assertDoesNotExist()
        compose.onNodeWithTag("webshop_col_ready_empty").assertIsDisplayed()
    }

    @Test
    fun loadingAndErrorLinesAreShown() {
        show(base.copy(orders = emptyList(), loading = true))
        text("webshop_message").assertTextEquals("Chargement…")
        compose.onNodeWithTag("webshop_board_empty").assertDoesNotExist()
    }

    @Test
    fun aFailureIsShownAboveTheBoardAndKeepsTheOrders() {
        show(base.copy(error = "HubRise n'est pas connecté."))

        text("webshop_message").assertTextEquals("HubRise n'est pas connecté.")
        compose.onNodeWithTag("webshop_card_2").assertIsDisplayed()
    }

    // ── Columns ───────────────────────────────────────────────────

    @Test
    fun theCardsSitInTheirColumnsWithTheirCounts() {
        show(base)

        text("webshop_col_new_count").assertTextEquals("3")
        text("webshop_col_kitchen_count").assertTextEquals("1")
        text("webshop_col_ready_count").assertTextEquals("2")
        compose.onNodeWithTag("webshop_card_1").assertIsDisplayed()
        compose.onNodeWithTag("webshop_card_3").assertIsDisplayed()
        compose.onNodeWithTag("webshop_card_4").assertIsDisplayed()
        compose.onNodeWithTag("webshop_card_6").assertDoesNotExist()
    }

    @Test
    fun theDoneButtonCountsFinishedOrdersAndSwitchesTheThirdColumn() {
        show(base)
        compose.onNodeWithText("Terminées · 1").assertIsDisplayed()
        val toggle = compose.onNodeWithTag("webshop_done_toggle").getUnclippedBoundsInRoot()
        assertTrue("a 56 dp touch target", toggle.height >= 56.dp)
        compose.onNodeWithTag("webshop_done_toggle").performClick()
        assertEquals(listOf("done"), tapped)
    }

    @Test
    fun withTheDoneViewTheThirdColumnListsFinishedOrders() {
        show(base.copy(showDone = true))

        text("webshop_col_done_count").assertTextEquals("1")
        compose.onNodeWithTag("webshop_card_6").assertIsDisplayed()
        compose.onNodeWithTag("webshop_card_4").assertDoesNotExist()
        text("webshop_card_6_time").assertTextEquals("Terminée")
        compose.onNodeWithTag("webshop_card_6_primary").assertDoesNotExist()
    }

    // ── Card content ──────────────────────────────────────────────

    @Test
    fun theChannelIsALogoWithAReadableNameAndAnUnknownOneItsName() {
        show(base.copy(orders = orders + webshopOrder(8, hubrise = "accepted", fiscal = "signed_n", source = "Wolt")))

        text("webshop_card_1_channel").assertContentDescriptionEquals("Deliveroo")
        text("webshop_card_2_channel").assertContentDescriptionEquals("Webshop")
        text("webshop_card_8_channel").assertTextEquals("Wolt")
    }

    @Test
    fun theLogosKeepTheirProportions() {
        val sources = listOf("deliveroo", "ubereats", "takeaway")
        show(base.copy(orders = sources.mapIndexed { i, s -> webshopOrder(i + 1L, source = s) }))

        // Width over height of the three view boxes.
        listOf(300f / 80f, 1052f / 170f, 177.2f / 35.7f).forEachIndexed { i, ratio ->
            val box = compose.onNodeWithTag("webshop_card_${i + 1}_channel").getUnclippedBoundsInRoot()
            assertEquals(ratio, box.width / box.height, 0.1f)
        }
    }

    @Test
    fun theTotalIsTheEnginesAmountThroughTheFormatter() {
        show(base)

        text("webshop_card_2_total").assertTextEquals("1 234,56 €")
        text("webshop_card_4_total").assertTextEquals("18,50 €")
    }

    @Test
    fun theKeyTimesFollowTheColumn() {
        show(base)

        text("webshop_card_1_time").assertTextEquals("8 min")
        text("webshop_card_3_time").assertTextEquals("12:45")
        text("webshop_card_4_time").assertTextEquals("12:40")
        text("webshop_card_5_time").assertTextEquals("En livraison")
    }

    @Test
    fun aNewOrderShowsItsNumberAndTheTimeAskedFor() {
        show(base)

        text("webshop_card_2_number").assertTextEquals("#4821")
        text("webshop_card_2_requested").assertTextEquals("Demandée pour 19:30")
        text("webshop_card_2_time").assertTextEquals("2 min")
        text("webshop_card_1_number").assertDoesNotExist()
        text("webshop_card_1_requested").assertDoesNotExist()
    }

    @Test
    fun theCardNamesTheCustomerTheServiceAndThePayment() {
        show(base)

        text("webshop_card_2_customer").assertTextEquals("Marie Dupont")
        text("webshop_card_2_service").assertTextEquals("Livraison")
        text("webshop_card_4_pay").assertTextEquals("À encaisser")
        text("webshop_card_3_pay").assertTextEquals("Payée")
        compose.onNodeWithTag("webshop_card_1_pay").assertDoesNotExist()
    }

    @Test
    fun itemsShowTheirNameInTheUiLanguageWithOptionsAndNotes() {
        show(base)

        text("webshop_card_2_item_0").assertTextContains("3×", substring = true)
        text("webshop_card_2_item_0").assertTextContains("Maki thon", substring = true)
        text("webshop_card_2_item_0").assert(!hasText("金枪鱼卷", substring = true))
        text("webshop_card_2_item_0").assertTextContains("sans wasabi", substring = true)
        text("webshop_card_2_item_0").assertTextContains("“bien froid”", substring = true)
    }

    @Test
    fun theChineseInterfaceLeadsWithTheChineseName() {
        show(base, language = AppLanguage.ZH)

        text("webshop_card_2_item_0").assertTextContains("金枪鱼卷", substring = true)
        text("webshop_card_2_item_0").assert(!hasText("Maki thon", substring = true))
    }

    @Test
    fun theAddressIsShownForAnOwnDeliveryOnly() {
        show(base)

        text("webshop_card_2_address").assertTextEquals("Rue Neuve 5, 4000 Liège")
        compose.onNodeWithTag("webshop_card_5_address").assertDoesNotExist()
        compose.onNodeWithTag("webshop_card_1_address").assertDoesNotExist()
    }

    @Test
    fun anOrderToCheckListsItsReasonsAndOffersNoAcceptButton() {
        show(base)

        text("webshop_card_1_review").assertTextContains("À vérifier avant d'accepter", substring = true)
        text("webshop_card_1_review").assertTextContains("Aucun article.", substring = true)
        compose.onNodeWithTag("webshop_card_1_primary").assertDoesNotExist()
        text("webshop_card_1_resync").assertTextEquals("Vérifier à nouveau")
        compose.onNodeWithTag("webshop_card_1_reject").assertIsDisplayed()
    }

    @Test
    fun aReasonSaysWhichProductOrChannelItIsAbout() {
        val reasons = listOf(Attention.UnknownProduct("T-104"), Attention.UnknownChannel("Wolt"), Attention.SoldByWeight("Riz"))
        val state = webshopState(1, "pending", resolution = "review", attention = reasons)
        show(base.copy(orders = listOf(webshopOrder(1, state = state))))

        listOf(
            "• Produit absent du menu : T-104",
            "• Canal inconnu « Wolt » : à configurer dans les réglages.",
            "• Produit vendu au poids (Riz) : personne ne le pèse à distance.",
        ).forEach { text("webshop_card_1_review").assertTextContains(it) }
    }

    @Test
    fun aLongOrderShowsTheRestOfItsItemsOnATapAndNeverHidesANote() {
        val items = List(12) { item("Article $it", null, 1, notes = if (it == 9) "sans sésame" else null) }
        show(base.copy(orders = listOf(webshopOrder(1, items = items, notes = "Sonnez deux fois"))))

        fun item(place: Int) = compose.onNodeWithTag("webshop_card_1_item_$place")
        item(4).assertIsDisplayed()
        item(5).assertDoesNotExist()
        item(9).assertTextContains("“sans sésame”")
        text("webshop_card_1_notes").assertTextEquals("“Sonnez deux fois”")
        compose.onNodeWithTag("webshop_card_1_primary").assertIsDisplayed()
        text("webshop_card_1_items_toggle").assertTextEquals("Voir les 12 articles")

        compose.onNodeWithTag("webshop_card_1_items_toggle").performClick()
        item(5).assertExists()
        item(11).assertExists()
        text("webshop_card_1_items_toggle").assertTextEquals("Réduire la liste")

        compose.onNodeWithTag("webshop_card_1_items_toggle").performScrollTo().performClick()
        item(5).assertDoesNotExist()
    }

    @Test
    fun aCancelledSignedOrderShowsItsBannerAndTheRefundButtonToAManager() {
        show(base.copy(orders = listOf(orders.last())))

        text("webshop_card_7_banner").assertTextContains("remboursement à confirmer par un manager", substring = true)
        text("webshop_card_7_primary").assertTextEquals("Rembourser")
    }

    @Test
    fun withoutAManagerTheBannerAsksForOneAndTheRefundButtonIsGone() {
        show(base.copy(isManager = false, orders = listOf(orders.last())))

        text("webshop_card_7_banner").assertTextContains("Un manager doit se connecter", substring = true)
        compose.onNodeWithTag("webshop_card_7_primary").assertDoesNotExist()
    }

    @Test
    fun oneLateOrderRaisesTheAlarmInTheSingular() {
        show(base)

        text("webshop_alarm").assertTextEquals("1 commande en ligne attend une réponse depuis trop longtemps")
    }

    @Test
    fun severalLateOrdersRaiseTheAlarmInThePlural() {
        show(base.copy(orders = listOf(1L, 2L).map { webshopOrder(it, createdAt = "2026-10-09T10:00:00Z") }))

        text("webshop_alarm").assertTextEquals("2 commandes en ligne attendent une réponse depuis trop longtemps")
    }

    @Test
    fun noAlarmWhenNothingWaitsForFiveMinutes() {
        show(base.copy(orders = listOf(webshopOrder(2, createdAt = "2026-10-09T10:28:00Z"))))

        compose.onNodeWithTag("webshop_alarm").assertDoesNotExist()
    }

    // ── Buttons ───────────────────────────────────────────────────

    @Test
    fun thePrimaryCaptionFollowsTheStatus() {
        show(base)

        text("webshop_card_2_primary").assertTextEquals("Accepter · prête à 13:10")
        text("webshop_card_3_primary").assertTextEquals("Commencer")
        text("webshop_card_4_primary").assertTextEquals("Espèces")
        text("webshop_card_4_collect_card").assertTextEquals("Carte")
        text("webshop_card_5_primary").assertTextEquals("Terminer")
    }

    @Test
    fun anOrderForLaterIsAcceptedForTheTimeTheCustomerAskedFor() {
        // The engine lists the requested time as the confirmed one until somebody sets another.
        val later = "2026-10-09T17:30:00Z"
        show(base.copy(orders = listOf(webshopOrder(1, requested = later, confirmed = later))))

        text("webshop_card_1_requested").assertTextEquals("Demandée pour 19:30")
        text("webshop_card_1_primary").assertTextEquals("Accepter · prête à 19:30")
    }

    @Test
    fun theButtonsCallTheirCallbacks() {
        show(base)

        compose.onNodeWithTag("webshop_card_2_primary").performScrollTo().performClick()
        compose.onNodeWithTag("webshop_card_2_reject").performScrollTo().performClick()
        compose.onNodeWithTag("webshop_card_1_resync").performScrollTo().performClick()
        compose.onNodeWithTag("webshop_card_4_collect_card").performClick()
        compose.onNodeWithTag("webshop_card_3_delay").performClick()
        compose.onNodeWithTag("webshop_card_3_reprint").performClick()

        assertEquals(listOf("primary:2", "reject:2", "resync:1", "card:4", "delay:3", "reprint:3"), tapped)
    }

    @Test
    fun aBusyCardCannotBeTappedAgain() {
        show(base.copy(busy = setOf(2L)))

        compose.onNodeWithTag("webshop_card_2_primary").assertIsNotEnabled()
        compose.onNodeWithTag("webshop_card_2_reject").assertIsNotEnabled()
        compose.onNodeWithTag("webshop_card_3_primary").assertIsDisplayed()
    }

    // ── Dialogs ───────────────────────────────────────────────────

    @Test
    fun theRejectDialogAsksForAReasonBeforeRefusing() {
        show(base.copy(dialog = WebshopDialog.RejectConfirm(2L)))

        compose.onNodeWithTag("pili_dialog").assertIsDisplayed()
        // Which order it is: the channel, the number, the customer and the total.
        text("webshop_dialog_channel").assertContentDescriptionEquals("Webshop")
        text("webshop_dialog_number").assertTextEquals("#4821")
        text("webshop_dialog_customer").assertTextEquals("Marie Dupont")
        text("webshop_dialog_total").assertTextEquals("1 234,56 €")
        text("webshop_reject_reason_out_of_stock").assertTextEquals("Rupture de stock")
        text("webshop_reject_reason_too_busy").assertTextEquals("Trop de commandes")
        text("webshop_reject_reason_closed").assertTextEquals("Restaurant fermé")
        text("webshop_reject_reason_other").assertTextEquals("Autre")
        compose.onNodeWithTag("confirm_ok").assertTextEquals("Refuser la commande")
        // Red and disabled until a reason is picked: a tap on it sends nothing.
        compose.onNodeWithTag("confirm_ok").assertIsNotEnabled()
        compose.onNodeWithTag("confirm_ok").performClick()
        compose.onNodeWithTag("webshop_reject_reason_closed").performClick()
        compose.onNodeWithTag("confirm_cancel").performClick()

        assertEquals(listOf("reason:CLOSED", "dismiss"), tapped)
    }

    @Test
    fun withAReasonPickedTheRedButtonConfirms() {
        show(base.copy(dialog = WebshopDialog.RejectConfirm(2L, RejectReason.TOO_BUSY)))

        compose.onNodeWithTag("confirm_ok").assertIsEnabled()
        compose.onNodeWithTag("confirm_ok").performClick()

        assertEquals(listOf("confirm-reject"), tapped)
    }

    @Test
    fun refuserSitsLeftAndAccepterTakesTheRestOfTheRow() {
        show(base)

        val card = compose.onNodeWithTag("webshop_card_2").getUnclippedBoundsInRoot()
        val reject = compose.onNodeWithTag("webshop_card_2_reject").getUnclippedBoundsInRoot()
        val primary = compose.onNodeWithTag("webshop_card_2_primary").getUnclippedBoundsInRoot()
        assertTrue("Refuser is left of Accepter", reject.right < primary.left)
        assertTrue("Accepter is much wider", primary.width > reject.width * 2)
        assertEquals("Accepter ends where the content of the card does", 0f, (card.right - primary.right).value, 1f)
        listOf(reject, primary).forEach { assertTrue("a 72 dp touch target", it.height >= 72.dp) }
    }

    @Test
    fun cardAndCashAreEquallyWideOnAnUnpaidReadyOrder() {
        show(base)

        val card = compose.onNodeWithTag("webshop_card_4_collect_card").getUnclippedBoundsInRoot()
        val cash = compose.onNodeWithTag("webshop_card_4_primary").getUnclippedBoundsInRoot()
        assertEquals(card.width.value, cash.width.value, 1f)
    }

    @Test
    fun anApprenticeSeesAcceptAndRefuserDisabledWithTheNote() {
        show(base.copy(canTakePayment = false))

        text("webshop_card_2_cashier_only").assertTextEquals("Réservé au serveur ou au gérant")
        compose.onNodeWithTag("webshop_card_2_primary").assertIsNotEnabled()
        compose.onNodeWithTag("webshop_card_2_reject").assertIsNotEnabled()
        // Collect by card and the cash handover are disabled too, with the note.
        text("webshop_card_4_cashier_only").assertTextEquals("Réservé au serveur ou au gérant")
        compose.onNodeWithTag("webshop_card_4_primary").assertIsNotEnabled()
        compose.onNodeWithTag("webshop_card_4_collect_card").assertIsNotEnabled()
        // Starting the kitchen needs no cashier rights: no note, the button works.
        compose.onNodeWithTag("webshop_card_3_cashier_only").assertDoesNotExist()
        compose.onNodeWithTag("webshop_card_3_primary").assertIsEnabled()
        compose.onNodeWithTag("webshop_card_3_primary").performClick()

        assertEquals(listOf("primary:3"), tapped)
    }

    @Test
    fun aServerOrAManagerSeesNoNoteAndEveryButtonEnabled() {
        show(base)

        compose.onNodeWithTag("webshop_card_2_cashier_only").assertDoesNotExist()
        compose.onNodeWithTag("webshop_card_2_primary").assertIsEnabled()
        compose.onNodeWithTag("webshop_card_2_reject").assertIsEnabled()
        compose.onNodeWithTag("webshop_card_4_collect_card").assertIsEnabled()
    }

    @Test
    fun theRefundDialogNamesTheAmountAndTheManager() {
        show(base.copy(dialog = WebshopDialog.RefundConfirm(7L)))

        compose.onNodeWithText("Rembourser 24,50 € ?", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Alice", substring = true).assertIsDisplayed()
        compose.onNodeWithTag("confirm_ok").performClick()

        assertEquals(listOf("confirm-refund"), tapped)
    }

    @Test
    fun theDelayDialogOffersFifteenThirtyAndFortyFiveMinutes() {
        show(base.copy(dialog = WebshopDialog.Delay(3L)))

        text("webshop_delay_current").assertTextEquals("Heure annoncée au client : 12:45")
        text("webshop_delay_15").assertTextEquals("+15 min", "13:00")
        text("webshop_delay_30").assertTextEquals("+30 min", "13:15")
        text("webshop_delay_45").assertTextEquals("+45 min", "13:30")
        compose.onNodeWithTag("webshop_delay_15").performClick()
        compose.onNodeWithTag("webshop_delay_30").performClick()
        compose.onNodeWithTag("webshop_delay_45").performClick()
        compose.onNodeWithTag("webshop_delay_cancel").performClick()

        assertEquals(listOf("minutes:15", "minutes:30", "minutes:45", "dismiss"), tapped)
    }

    @Test
    fun theReprintDialogOffersTheTwoTickets() {
        show(base.copy(dialog = WebshopDialog.Reprint(4L)))

        text("webshop_dialog_total").assertTextEquals("18,50 €")
        text("webshop_reprint_kitchen").assertTextEquals("Ticket cuisine")
        text("webshop_reprint_customer").assertTextEquals("Ticket client")
        compose.onNodeWithTag("webshop_reprint_kitchen").performClick()
        compose.onNodeWithTag("webshop_reprint_customer").performClick()
        compose.onNodeWithTag("webshop_reprint_cancel").performClick()

        assertEquals(listOf("kitchen", "customer", "dismiss"), tapped)
    }

    @Test
    fun aTapOutsideTheDelayCardDismissesIt() {
        show(base.copy(dialog = WebshopDialog.Delay(3L)))

        compose.onNodeWithTag("pili_dialog_scrim").performTouchInput { click(Offset(4f, 4f)) }

        assertEquals(listOf("dismiss"), tapped)
    }

    @Test
    fun aDialogWhoseOrderIsGoneIsNotDrawn() {
        show(base.copy(dialog = WebshopDialog.RejectConfirm(99L)))

        compose.onNodeWithTag("pili_dialog").assertDoesNotExist()
    }

    @Test
    fun inChineseTheOptionsCarryTheirMenuNamesAndTheOrdersTextForTheOthers() {
        val withOptions = item(options = listOf(option("Riz vinaigré", "醋饭"), option("Baguettes")))
        show(base.copy(orders = listOf(webshopOrder(1, items = listOf(withOptions)))), AppLanguage.ZH)

        text("webshop_card_1_item_0").assertTextContains("醋饭 · Baguettes")
    }

    @Test
    fun inFrenchTheOptionsKeepTheOrdersText() {
        val withOptions = item(options = listOf(option("Riz vinaigré", "醋饭"), option("Baguettes")))
        show(base.copy(orders = listOf(webshopOrder(1, items = listOf(withOptions)))))

        text("webshop_card_1_item_0").assertTextContains("Riz vinaigré · Baguettes")
    }

    @Test
    fun aRemovedOptionNeverReadsAsAnOrderedOne() {
        val withOptions =
            item(options = listOf(option("Wasabi", "芥末", removed = true), option("Gingembre", removed = true), option("Avocat")))
        val state = base.copy(orders = listOf(webshopOrder(1, items = listOf(withOptions))))
        var language by mutableStateOf(AppLanguage.FR)
        compose.setContent { PiliTheme { ProvideUiText(language, catalog) { WebshopContent(state, callbacks) } } }

        for ((shown, expected) in listOf(
            AppLanguage.FR to "SANS Wasabi · SANS Gingembre · Avocat",
            AppLanguage.EN to "WITHOUT Wasabi · WITHOUT Gingembre · Avocat",
            AppLanguage.ZH to "不要 芥末 · 不要 Gingembre · Avocat",
        )) {
            language = shown
            text("webshop_card_1_item_0").assertTextContains(expected)
        }
    }

    @Test
    fun anOptionTakenTwiceShowsItsQuantity() {
        val withOptions = item(options = listOf(option("Soja sucrée", quantity = 2), option("Riz vinaigré")))
        show(base.copy(orders = listOf(webshopOrder(1, items = listOf(withOptions)))))

        text("webshop_card_1_item_0").assertTextContains("2× Soja sucrée · Riz vinaigré")
    }

    // ── The eight fixes of the online tab audit ───────────────────

    private fun one(order: WebshopOrderSummary) = base.copy(orders = listOf(order))

    @Test
    fun theDelayDialogOfAPlatformOffersOnlyItsOwnMinutes() {
        val deliveroo = webshopOrder(3, hubrise = "accepted", fiscal = "signed_n", confirmed = "2026-10-09T10:45:00Z")
        show(one(deliveroo.copy(delayChoices = listOf(4L, 6L, 10L))).copy(dialog = WebshopDialog.Delay(3L)))

        text("webshop_delay_4").assertTextEquals("+4 min", "12:49")
        text("webshop_delay_10").assertTextEquals("+10 min", "12:55")
        text("webshop_delay_15").assertDoesNotExist()
    }

    @Test
    fun theTimesBesideAccepterChangeTheTimeOfTheButton() {
        val order = webshopOrder(1).copy(acceptChoices = AcceptChoices(AcceptFrom.NOW, listOf(15L, 30L), proposed = 15L))
        var state by mutableStateOf(one(order))
        compose.setContent { PiliTheme { ProvideUiText(AppLanguage.FR, catalog) { WebshopContent(state, callbacks) } } }

        text("webshop_card_1_primary").assertTextEquals("Accepter · prête à 12:45")
        text("webshop_card_1_minutes_15").assertTextEquals("15 min", "12:45").assertIsSelected()
        compose.onNodeWithTag("webshop_card_1_minutes_30").performClick()
        assertEquals(listOf("pick:1:30"), tapped)

        state = state.copy(minutes = mapOf(1L to 30L))
        text("webshop_card_1_primary").assertTextEquals("Accepter · prête à 13:00")
        text("webshop_card_1_minutes_30").assertIsSelected()
        text("webshop_card_1_minutes_15").assertIsNotSelected()
    }

    @Test
    fun aPlatformCardGivesTheSupportAndItsCodeApartFromTheNote() {
        val state = webshopState(1, "pending").copy(channelKind = "platform")
        val order = webshopOrder(1, notes = "Sans oignon", state = state).copy(customerPhone = "+3225551234", phoneAccessCode = "7788")
        show(one(order))

        text("webshop_card_1_phone").assertTextEquals("Support Deliveroo : +3225551234 · code à donner : 7788")
        text("webshop_card_1_notes").assertTextEquals("“Sans oignon”")
    }

    @Test
    fun aWebshopCardGivesTheCustomersNumber() {
        show(one(webshopOrder(1, source = "Webshop").copy(customerPhone = "+32470123456")))

        text("webshop_card_1_phone").assertTextEquals("Client : +32470123456")
    }

    @Test
    fun theExtrasAndTheChangeStandApartFromTheNote() {
        val extras = listOf(ExtraLabel("Baguettes", "筷子", "Chopsticks"), ExtraLabel("Sauce soja", "酱油", "Soy sauce"))
        show(one(webshopOrder(1).copy(extras = extras, cashTenderedCents = 5_000L, cashChangeCents = 1_250L)))

        text("webshop_card_1_extras").assertTextEquals("Extras : Baguettes, Sauce soja")
        text("webshop_card_1_change").assertTextEquals("Rendre 12,50 € sur 50,00 €")
        text("webshop_card_1_notes").assertDoesNotExist()
    }

    @Test
    fun aLateKitchenCardSaysHowLateItIs() {
        show(one(webshopOrder(3, hubrise = "accepted", fiscal = "signed_n", confirmed = "2026-10-09T10:10:00Z")))

        text("webshop_card_3_time").assertTextEquals("+20 min  12:10")
    }

    @Test
    fun aKitchenTicketThatDidNotComeOutSaysSoOnTheCardWithItsButton() {
        show(one(webshopOrder(3, hubrise = "accepted", fiscal = "signed_n").copy(kitchenSlipMissing = true)))

        compose.onNodeWithText("Ticket cuisine non imprimé").assertIsDisplayed()
        compose.onNodeWithTag("webshop_card_3_slip_print").performClick()

        assertEquals(listOf("missing:3"), tapped)
    }

    @Test
    fun theBoardSaysSinceWhenNoOrderArrives() {
        var state by mutableStateOf(base.copy(link = LinkProblem.Down(NOW.minusSeconds(300))))
        compose.setContent { PiliTheme { ProvideUiText(AppLanguage.FR, catalog) { WebshopContent(state, callbacks) } } }
        text("webshop_link").assertTextContains("Liaison coupée depuis 12:25", substring = true)

        state = state.copy(link = LinkProblem.Down(null))
        text("webshop_link").assertTextContains("Pas de liaison", substring = true)
        state = state.copy(link = LinkProblem.Refused)
        text("webshop_link").assertTextContains("refuse ce POS", substring = true)
        state = state.copy(link = null)
        text("webshop_link").assertDoesNotExist()
    }

    private val cancellable = webshopOrder(3, hubrise = "accepted", fiscal = "signed_n", totalCents = 2_450).copy(canCancel = true)

    @Test
    fun anAcceptedOrderHasAnAnnulerButton() {
        show(one(cancellable))

        text("webshop_card_3_cancel").assertTextEquals("Annuler")
        compose.onNodeWithTag("webshop_card_3_cancel").performClick()
        text("webshop_card_3_primary").assertTextEquals("Commencer")

        assertEquals(listOf("cancel:3"), tapped)
    }

    @Test
    fun theCancelDialogNamesTheRefundAndWaitsForAReason() {
        var state by mutableStateOf(one(cancellable).copy(dialog = WebshopDialog.Cancel(3L)))
        compose.setContent { PiliTheme { ProvideUiText(AppLanguage.FR, catalog) { Box { WebshopDialogs(state, callbacks) } } } }

        compose.onNodeWithText("24,50 € lui sont remboursés", substring = true).assertIsDisplayed()
        compose.onNodeWithTag("confirm_ok").assertIsNotEnabled()
        text("webshop_cancel_reason_customer").assertTextEquals("Demande du client")
        compose.onNodeWithTag("webshop_cancel_reason_customer").performClick()
        state = state.copy(dialog = WebshopDialog.Cancel(3L, CancelReason.CUSTOMER))
        compose.onNodeWithTag("confirm_ok").performClick()
        assertEquals(listOf("cancel-reason:CUSTOMER", "confirm-cancel"), tapped)

        state = state.copy(dialog = WebshopDialog.Cancel(3L, CancelReason.CUSTOMER, askingPin = true))
        compose.onNodeWithTag("webshop_cancel_pin").assertExists()
        compose.onNodeWithText("Votre PIN confirme l’annulation.", substring = true).assertExists()
    }

    @Test
    fun cancellingAnUnpaidOrderSaysThatNothingIsPaid() {
        val unpaid = cancellable.copy(webshop = webshopState(3, "signed_p", paymentMode = "unpaid"))
        show(one(unpaid).copy(dialog = WebshopDialog.Cancel(3L)))

        compose.onNodeWithText("Rien n’est encore payé", substring = true).assertIsDisplayed()
    }

    @Test
    fun aPlatformWithoutCancellationGivesItsSupportToCall() {
        val state = webshopState(3, "signed_n").copy(channelKind = "platform")
        val order = webshopOrder(3, hubrise = "accepted", state = state)
        var shown by mutableStateOf(order.copy(customerPhone = "+3225551234", phoneAccessCode = "7788"))
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) {
                    Box { WebshopDialogs(one(shown).copy(dialog = WebshopDialog.CancelByPhone(3L)), callbacks) }
                }
            }
        }

        text("webshop_cancel_phone").assertTextEquals("Support Deliveroo : +3225551234 · code à donner : 7788")
        compose.onNodeWithTag("confirm_ok").assertDoesNotExist()
        compose.onNodeWithTag("webshop_cancel_call_close").performClick()
        assertEquals(listOf("dismiss"), tapped)

        shown = order
        text("webshop_cancel_no_phone").assertTextEquals("Le numéro est dans l’application Deliveroo.")
    }

    @Test
    fun foldingAListSaysThatTheCardsMoved() {
        show(base.copy(orders = listOf(webshopOrder(1, items = List(8) { item() }))))

        compose.onNodeWithTag("webshop_card_1_items_toggle").performClick()

        assertEquals(listOf("moved"), tapped)
    }
}
