package dev.nuagemagique.pilipos.feature.webshop

import dev.nuagemagique.pilipos.i18n.AppLanguage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.pos_ffi.AcceptChoices
import uniffi.pos_ffi.AcceptFrom
import uniffi.pos_ffi.Attention
import uniffi.pos_ffi.ExtraLabel
import uniffi.pos_ffi.WebshopOrderSummary
import java.time.Instant

/** The pure rules of the board: the column of an order, its buttons, its notices and its key time. */
@Suppress("LargeClass", "TooManyFunctions")
class WebshopRulesTest {
    private fun stage(
        hubrise: String?,
        fiscal: String? = "signed_n",
    ) = WebshopRules.stageOf(webshopOrder(1, hubrise = hubrise, fiscal = fiscal))

    @Test
    fun theColumnFollowsTheHubriseStatus() {
        assertEquals(Stage.NEW, stage("new", "pending"))
        assertEquals(Stage.NEW, stage("received", "pending"))
        assertEquals(Stage.NEW, stage(null, "pending"))
        assertEquals(Stage.NEW, stage("something-new"))
        assertEquals(Stage.KITCHEN, stage("accepted"))
        assertEquals(Stage.KITCHEN, stage("in_preparation"))
        assertEquals(Stage.READY, stage("awaiting_collection"))
        assertEquals(Stage.READY, stage("in_delivery"))
        assertEquals(Stage.DONE, stage("completed"))
        assertEquals(Stage.DONE, stage("rejected"))
        assertEquals(Stage.DONE, stage("cancelled"))
    }

    @Test
    fun aCancelledSignedOrderWaitsInTheFirstColumnAndAFinishedFiscalStateIsDone() {
        assertEquals(Stage.NEW, stage("cancelled", "refund_pending"))
        assertEquals(Stage.NEW, stage("cancelled", "cancel_pending"))
        assertEquals(Stage.DONE, stage("accepted", "refunded"))
        assertEquals(Stage.DONE, stage("accepted", "closed"))
        assertEquals(Stage.DONE, stage("accepted", "voided"))
        assertEquals(Stage.DONE, stage("accepted", "rejected"))
    }

    @Test
    fun anOrderWithoutAWebshopRecordCountsAsPending() {
        val order = webshopOrder(1, hubrise = "new", fiscal = null)

        assertEquals("pending", WebshopRules.fiscalOf(order))
        assertEquals("new", WebshopRules.statusOf(order.copy(hubriseStatus = null)))
    }

    private fun ids(
        orders: List<WebshopOrderSummary>,
        stage: Stage,
    ) = WebshopRules.byStage(orders).getValue(stage).map { it.id }

    @Test
    fun theOrdersAreGroupedByColumn() {
        val orders =
            listOf(
                webshopOrder(1, hubrise = "accepted", fiscal = "signed_n"),
                webshopOrder(2),
                webshopOrder(3, hubrise = "accepted", fiscal = "signed_n"),
                webshopOrder(4, hubrise = "completed", fiscal = "signed_n"),
            )

        assertEquals(listOf(2L), ids(orders, Stage.NEW))
        assertEquals(listOf(1L, 3L), ids(orders, Stage.KITCHEN))
        assertEquals(emptyList<Long>(), ids(orders, Stage.READY))
        assertEquals(listOf(4L), ids(orders, Stage.DONE))
    }

    @Test
    fun theNewOrderThatWaitsLongestComesFirst() {
        val orders =
            listOf(
                webshopOrder(1, createdAt = "2026-10-09T10:25:00Z"),
                webshopOrder(2, createdAt = "?"),
                // SQLite's own format, without a zone: UTC.
                webshopOrder(3, createdAt = "2026-10-09 10:20:00"),
                webshopOrder(4, createdAt = "2026-10-09T10:28:00Z"),
            )

        assertEquals(listOf(3L, 1L, 4L, 2L), ids(orders, Stage.NEW))
    }

    @Test
    fun theKitchenAndTheReadyColumnFollowThePromisedTime() {
        for ((status, stage) in listOf("accepted" to Stage.KITCHEN, "awaiting_collection" to Stage.READY)) {
            fun order(
                id: Long,
                confirmed: String?,
                created: String,
            ) = webshopOrder(id, hubrise = status, fiscal = "signed_n", confirmed = confirmed, createdAt = created)
            val orders =
                listOf(
                    order(1, null, "2026-10-09T10:05:00Z"),
                    order(2, "2026-10-09T11:00:00Z", "2026-10-09T10:00:00Z"),
                    // The same instant written with an offset is not sorted as text.
                    order(3, "2026-10-09T12:45:00+02:00", "2026-10-09T10:10:00Z"),
                    order(4, null, "2026-10-09T10:01:00Z"),
                    order(5, "2026-10-09T11:00:00Z", "2026-10-09T09:00:00Z"),
                )

            assertEquals(listOf(3L, 5L, 2L, 4L, 1L), ids(orders, stage))
        }
    }

    @Test
    fun theLastFinishedOrderComesFirst() {
        val orders =
            listOf("2026-10-09T10:00:00Z", "?", "2026-10-09T10:20:00Z", "2026-10-09T10:10:00Z").mapIndexed { i, created ->
                webshopOrder(i + 1L, hubrise = "completed", fiscal = "signed_n", createdAt = created)
            }

        assertEquals(listOf(3L, 4L, 1L, 2L), ids(orders, Stage.DONE))
    }

    @Test
    fun theChannelIsReadFromTheSourceWhateverItsCase() {
        fun logo(source: String) = (OrderChannel.of(source) as? OrderChannel.Platform)?.logo

        assertEquals(PlatformLogo.DELIVEROO, logo("deliveroo"))
        assertEquals(PlatformLogo.DELIVEROO, logo("Deliveroo BE"))
        assertEquals(PlatformLogo.UBER_EATS, logo("UBEREATS"))
        assertEquals(PlatformLogo.UBER_EATS, logo("Uber Eats"))
        assertEquals(PlatformLogo.TAKEAWAY, logo("Takeaway.com"))
        assertEquals(PlatformLogo.TAKEAWAY, logo("Just Eat"))
        assertEquals(OrderChannel.OwnWebshop, OrderChannel.of("Webshop"))
        assertEquals(OrderChannel.OwnWebshop, OrderChannel.of("web"))
        assertEquals(OrderChannel.Other("Wolt"), OrderChannel.of("Wolt"))
    }

    private fun longOrder(
        count: Int,
        notedPlaces: Set<Int> = emptySet(),
    ) = webshopOrder(1, items = List(count) { item("Article $it", notes = if (it in notedPlaces) "sans sel" else null) })

    @Test
    fun aLongOrderIsFoldedToItsFirstFiveItems() {
        fun places(
            order: WebshopOrderSummary,
            expanded: Boolean = false,
        ) = WebshopRules.visibleItems(order, expanded).map { it.index }

        assertEquals((0..5).toList(), places(longOrder(6)))
        assertFalse(WebshopRules.canFold(longOrder(6)))
        assertEquals((0..4).toList(), places(longOrder(12)))
        assertTrue(WebshopRules.canFold(longOrder(12)))
        assertEquals((0..11).toList(), places(longOrder(12), expanded = true))
    }

    @Test
    fun anItemWithANoteIsNeverFoldedAway() {
        val noted = longOrder(12, notedPlaces = setOf(8, 11))

        assertEquals(listOf(0, 1, 2, 3, 4, 8, 11), WebshopRules.visibleItems(noted, expanded = false).map { it.index })
        assertTrue(WebshopRules.canFold(noted))
        // Every later item has a note: nothing is hidden, so there is no button.
        assertFalse(WebshopRules.canFold(longOrder(7, notedPlaces = setOf(5, 6))))
    }

    @Test
    fun anItemWithARemovedOptionIsNeverFoldedAway() {
        val order = longOrder(12)
        val without = order.items[9].copy(options = listOf(option("Wasabi", removed = true)))
        val items = order.items.mapIndexed { place, item -> if (place == 9) without else item }

        val shown = WebshopRules.visibleItems(order.copy(items = items), expanded = false)

        assertEquals(listOf(0, 1, 2, 3, 4, 9), shown.map { it.index })
    }

    @Test
    fun aDelayIsOnlyOfferedWithTheMinutesTheEngineAllows() {
        val kitchen = webshopOrder(1, hubrise = "accepted", fiscal = "signed_n")

        assertFalse(WebshopRules.canDelay(kitchen))
        assertTrue(WebshopRules.canDelay(kitchen.copy(delayChoices = listOf(4L, 6L, 10L))))
    }

    private fun platformOrder(
        id: Long,
        source: String = "Deliveroo",
        fiscal: String = "signed_n",
    ) = webshopOrder(id, hubrise = "accepted", source = source, state = webshopState(id, fiscal).copy(channelKind = "platform"))

    @Test
    fun anAcceptedOrderIsCancelledHereOrByPhoneAndANewOneNeither() {
        val uber = platformOrder(1, "Uber Eats").copy(canCancel = true)
        val own = webshopOrder(2, hubrise = "accepted", fiscal = "signed_p", source = "Webshop").copy(canCancel = true)

        assertEquals(CancelOffer.HERE, WebshopRules.cancelOffer(uber))
        assertEquals(CancelOffer.HERE, WebshopRules.cancelOffer(own))
        assertEquals(CancelOffer.BY_PHONE, WebshopRules.cancelOffer(platformOrder(3)))
        assertNull(WebshopRules.cancelOffer(webshopOrder(4)))
        assertNull(WebshopRules.cancelOffer(platformOrder(5).copy(hubriseStatus = "completed")))
        // An own webshop order that cannot be cancelled any more has no support to call.
        assertNull(WebshopRules.cancelOffer(own.copy(canCancel = false)))
    }

    @Test
    fun aPlatformNumberIsItsSupportWithItsCodeAndTheWebshopsIsTheCustomer() {
        val platform = platformOrder(1).copy(customerPhone = "+3225551234", phoneAccessCode = "7788")
        val own = webshopOrder(2, source = "Webshop").copy(customerPhone = "+32470123456", phoneAccessCode = "7788")

        assertEquals(OrderPhone("+3225551234", support = "Deliveroo", code = "7788"), WebshopRules.phone(platform))
        assertEquals(OrderPhone("+32470123456", support = null, code = null), WebshopRules.phone(own))
        assertNull(WebshopRules.phone(platform.copy(phoneAccessCode = " "))?.code)
        assertNull(WebshopRules.phone(platform.copy(customerPhone = " ")))
        assertNull(WebshopRules.phone(webshopOrder(3)))
    }

    @Test
    fun theExtrasAreNamedInTheLanguageOfTheStaff() {
        val order = webshopOrder(1).copy(extras = listOf(ExtraLabel("Baguettes", "筷子", "Chopsticks"), ExtraLabel("Gingembre", "", "")))

        assertEquals(listOf("Baguettes", "Gingembre"), WebshopRules.extras(order, AppLanguage.FR))
        assertEquals(listOf("筷子", "Gingembre"), WebshopRules.extras(order, AppLanguage.ZH))
        assertEquals(listOf("Chopsticks", "Gingembre"), WebshopRules.extras(order, AppLanguage.EN))
    }

    @Test
    fun aCardInHandTurnsAmberFiveMinutesBeforeItsTimeAndRedAMinuteAfter() {
        fun pace(
            confirmed: String?,
            hubrise: String = "accepted",
        ) = WebshopRules.pace(webshopOrder(1, hubrise = hubrise, fiscal = "signed_n", confirmed = confirmed), NOW)

        assertEquals(Pace.OnTime, pace("2026-10-09T10:36:00Z"))
        assertEquals(Pace.Soon, pace("2026-10-09T10:35:00Z"))
        assertEquals(Pace.Soon, pace("2026-10-09T10:29:01Z"))
        assertEquals(Pace.Late(1L), pace("2026-10-09T10:29:00Z"))
        assertEquals(Pace.Late(20L), pace("2026-10-09T10:10:00Z", hubrise = "awaiting_collection"))
        // On its way, not answered, finished or without a time: no colour.
        assertNull(pace("2026-10-09T10:10:00Z", hubrise = "in_delivery"))
        assertNull(pace("2026-10-09T10:10:00Z", hubrise = "completed"))
        assertNull(pace(null))
        assertNull(WebshopRules.pace(webshopOrder(1, confirmed = "2026-10-09T10:10:00Z"), NOW))
    }

    @Test
    fun theTimesBesideAccepterCountFromNowOrFromThePromisedTime() {
        val fromNow = webshopOrder(1).copy(acceptChoices = AcceptChoices(AcceptFrom.NOW, listOf(15L, 30L), proposed = 15L))
        val promised =
            webshopOrder(2, confirmed = "2026-10-09T11:00:00Z")
                .copy(acceptChoices = AcceptChoices(AcceptFrom.PROMISED, listOf(0L, 10L), proposed = 0L))

        assertEquals(listOf(AcceptChoice(15L, "12:45"), AcceptChoice(30L, "13:00")), WebshopRules.acceptChoices(fromNow, NOW))
        assertEquals("12:45", WebshopRules.acceptClock(fromNow, NOW))
        assertEquals("13:00", WebshopRules.acceptClock(fromNow, NOW, 30L))
        assertEquals(listOf(AcceptChoice(0L, "13:00"), AcceptChoice(10L, "13:10")), WebshopRules.acceptChoices(promised, NOW))
        assertEquals("13:00", WebshopRules.acceptClock(promised, NOW))
        assertEquals(emptyList<AcceptChoice>(), WebshopRules.acceptChoices(webshopOrder(3), NOW))

        // Another day: the buttons keep to the hour, "Accepter" says the day.
        val tomorrow = promised.copy(confirmedTime = "2026-10-10T11:00:00Z")
        assertEquals(listOf(AcceptChoice(0L, "13:00"), AcceptChoice(10L, "13:10")), WebshopRules.acceptChoices(tomorrow, NOW))
        assertEquals("10/10 13:00", WebshopRules.acceptClock(tomorrow, NOW))
    }

    @Test
    fun theTimeIsFixedOnlyWhenTheSourceSetOneAndTakesNoOther() {
        val timed = webshopOrder(1, confirmed = "2026-10-09T11:00:00Z")
        val choices = AcceptChoices(AcceptFrom.PROMISED, listOf(0L, 10L), proposed = 0L)
        assertTrue(WebshopRules.hasFixedTime(timed))
        assertFalse(WebshopRules.hasFixedTime(timed.copy(acceptChoices = choices)))
        assertFalse(WebshopRules.hasFixedTime(webshopOrder(2).copy(confirmedTime = null)))
    }

    @Test
    fun onlyASignedThenCancelledOrderWaitsForSettling() {
        assertTrue(WebshopRules.waitsForSettling(webshopOrder(1, hubrise = "cancelled", fiscal = "refund_pending")))
        assertTrue(WebshopRules.waitsForSettling(webshopOrder(2, hubrise = "cancelled", fiscal = "cancel_pending")))
        assertFalse(WebshopRules.waitsForSettling(webshopOrder(3)))
        assertFalse(WebshopRules.waitsForSettling(webshopOrder(4, hubrise = "cancelled", fiscal = "refunded")))
    }

    @Test
    fun aPlatformOrderIsLateAfterTwoMinutesTheOwnWebshopAfterFive() {
        val now = Instant.parse("2026-10-09T10:03:00Z")
        val created = "2026-10-09T10:00:00Z"
        val platform = webshopOrder(1, state = webshopState(1, "pending").copy(channelKind = "platform")).copy(createdAt = created)
        val own = webshopOrder(2, state = webshopState(2, "pending").copy(channelKind = "webshop")).copy(createdAt = created)

        assertTrue(WebshopRules.isLate(platform, now))
        assertFalse(WebshopRules.isLate(own, now))
    }

    @Test
    fun theButtonsOfACardFollowItsState() {
        val new = webshopOrder(1)
        val kitchen = webshopOrder(2, hubrise = "accepted", fiscal = "signed_n").copy(delayChoices = listOf(15L))
        val readyUnpaid = webshopOrder(3, hubrise = "awaiting_collection", fiscal = "signed_p")
        val done = webshopOrder(4, hubrise = "completed", fiscal = "signed_n")

        assertTrue(WebshopRules.canReject(new))
        assertFalse(WebshopRules.canReject(kitchen))
        assertTrue(WebshopRules.canDelay(kitchen))
        assertFalse(WebshopRules.canDelay(new))
        assertTrue(WebshopRules.canReprint(kitchen))
        assertTrue(WebshopRules.canReprint(readyUnpaid))
        assertFalse(WebshopRules.canReprint(new))
        assertFalse(WebshopRules.canReprint(done))
        assertTrue(WebshopRules.canCollectByCard(readyUnpaid))
        assertFalse(WebshopRules.canCollectByCard(kitchen.copy(webshop = webshopState(2, "signed_p"))))
    }

    @Test
    fun theCaptionOfEachPrimaryActionIsAVueKey() {
        assertEquals("webshop_action_accept", PrimaryAction.ACCEPT.labelKey)
        assertEquals("webshop_action_prepare", PrimaryAction.PREPARE.labelKey)
        assertEquals("webshop_action_ready", PrimaryAction.READY.labelKey)
        assertEquals("webshop_action_out_for_delivery", PrimaryAction.OUT_FOR_DELIVERY.labelKey)
        assertEquals("webshop_action_complete", PrimaryAction.COMPLETE.labelKey)
        assertEquals("webshop_action_collect_cash", PrimaryAction.COLLECT_CASH.labelKey)
        assertEquals("webshop_action_refund", PrimaryAction.REFUND.labelKey)
        assertEquals("webshop_action_close_cancelled", PrimaryAction.CLOSE_CANCELLED.labelKey)
    }

    @Test
    fun theActionsThatSignOrHandOverNeedTheCashierRights() {
        val needs = PrimaryAction.entries.filter { it.needsCashier }.toSet()

        assertEquals(
            setOf(
                PrimaryAction.ACCEPT,
                PrimaryAction.COLLECT_CASH,
                PrimaryAction.COMPLETE,
                PrimaryAction.CLOSE_CANCELLED,
                PrimaryAction.REFUND,
            ),
            needs,
        )
    }

    @Test
    fun anApprenticeGetsTheNoteOnlyWhenACardHasAButtonItMayNotUse() {
        val new = webshopOrder(1)
        val review = webshopOrder(2, state = webshopState(2, "pending", resolution = "review", attention = listOf(Attention.NoItems)))
        val kitchen = webshopOrder(3, hubrise = "accepted", fiscal = "signed_n")
        val readyUnpaid = webshopOrder(4, hubrise = "awaiting_collection", fiscal = "signed_p")
        val readyPrepaid = webshopOrder(5, hubrise = "awaiting_collection", fiscal = "signed_n")
        val done = webshopOrder(6, hubrise = "completed", fiscal = "signed_n")

        // Accept and reject, reject alone on an order to check, collect, complete: all need the cashier rights.
        assertTrue(WebshopRules.cashierNoteNeeded(new, isManager = false, canTakePayment = false))
        assertTrue(WebshopRules.cashierNoteNeeded(review, isManager = false, canTakePayment = false))
        assertTrue(WebshopRules.cashierNoteNeeded(readyUnpaid, isManager = false, canTakePayment = false))
        assertTrue(WebshopRules.cashierNoteNeeded(readyPrepaid, isManager = false, canTakePayment = false))
        // Preparing and a finished order need nothing.
        assertFalse(WebshopRules.cashierNoteNeeded(kitchen, isManager = false, canTakePayment = false))
        assertFalse(WebshopRules.cashierNoteNeeded(done, isManager = false, canTakePayment = false))
        // A server or a manager never sees it.
        listOf(new, review, kitchen, readyUnpaid, readyPrepaid, done).forEach {
            assertFalse(WebshopRules.cashierNoteNeeded(it, isManager = true, canTakePayment = true))
        }
    }

    @Test
    fun theFourRejectReasonsHaveTheirVueKeysInOrder() {
        assertEquals(
            listOf(
                "webshop_reject_reason_out_of_stock",
                "webshop_reject_reason_too_busy",
                "webshop_reject_reason_closed",
                "webshop_reject_reason_other",
            ),
            RejectReason.entries.map { it.labelKey },
        )
    }

    @Test
    fun theRefundIsOfferedToAManagerOnlyAndTheCloseToEveryone() {
        val refund = webshopOrder(1, hubrise = "cancelled", fiscal = "refund_pending")
        val close = webshopOrder(2, hubrise = "cancelled", fiscal = "cancel_pending")

        assertEquals(PrimaryAction.REFUND, WebshopRules.nextAction(refund, isManager = true))
        assertNull(WebshopRules.nextAction(refund, isManager = false))
        assertEquals(PrimaryAction.CLOSE_CANCELLED, WebshopRules.nextAction(close, isManager = false))
    }

    @Test
    fun anOrderToCheckListsItsReasonsWithoutDoublesAndFallsBackToOne() {
        val reasons =
            listOf(
                Attention.NoItems,
                Attention.UnknownProduct("sku"),
                Attention.UnknownProduct("other"),
                Attention.UnknownProduct("sku"),
                Attention.MissingServiceType,
            )
        val review = webshopOrder(1, state = webshopState(1, "pending", resolution = "review", attention = reasons))
        val silent = webshopOrder(2, state = webshopState(2, "pending", resolution = "review"))

        assertTrue(WebshopRules.needsReview(review))
        assertEquals(
            listOf(
                ReviewReason("webshop_attention_no_items"),
                ReviewReason("webshop_attention_unknown_product", "sku"),
                ReviewReason("webshop_attention_unknown_product", "other"),
                ReviewReason("webshop_attention_missing_service_type"),
            ),
            WebshopRules.reviewReasons(review),
        )
        assertEquals(listOf(ReviewReason("webshop_attention_unknown_product")), WebshopRules.reviewReasons(silent))
        assertFalse(WebshopRules.needsReview(webshopOrder(3)))
        assertFalse(
            WebshopRules.needsReview(
                webshopOrder(4, hubrise = "accepted", fiscal = "signed_n", state = webshopState(4, "signed_n", "review")),
            ),
        )
    }

    @Test
    fun everyAttentionHasTheCodeThatNamesItsText() {
        val all =
            mapOf(
                Attention.UnknownChannel("c") to "unknown_channel",
                Attention.MissingServiceType to "missing_service_type",
                Attention.NoItems to "no_items",
                Attention.ItemWithoutRef("i") to "item_without_ref",
                Attention.UnknownProduct("p") to "unknown_product",
                Attention.UnknownOption("o", "r") to "unknown_option",
                Attention.UnknownCharge("c") to "unknown_charge",
                Attention.SoldByWeight("q") to "sold_by_weight",
                Attention.FractionalQuantity("q") to "fractional_quantity",
                Attention.BadPrice("b") to "bad_price",
                Attention.VatMismatch("v", "6", uniffi.pos_ffi.VatCode.A) to "vat_mismatch",
                Attention.Discount("d") to "discount",
                Attention.TotalMismatch(1L, 2L) to "total_mismatch",
                Attention.PaymentUnclear(1L, 2L) to "payment_unclear",
                Attention.ChangedAfterSigning to "changed_after_signing",
            )

        all.forEach { (attention, code) -> assertEquals(code, WebshopRules.attentionCode(attention)) }
    }

    @Test
    fun aReasonNamesWhatItIsAbout() {
        fun subject(attention: Attention) =
            WebshopRules
                .reviewReasons(webshopOrder(1, state = webshopState(1, "pending", resolution = "review", attention = listOf(attention))))
                .single()
                .subject

        assertEquals("Wolt", subject(Attention.UnknownChannel("Wolt")))
        assertEquals("Poke", subject(Attention.ItemWithoutRef("Poke")))
        assertEquals("OPT-3 · T-104", subject(Attention.UnknownOption(skuRef = "T-104", optionRef = "OPT-3")))
        assertEquals("Sac", subject(Attention.UnknownCharge("Sac")))
        assertEquals("T-1", subject(Attention.SoldByWeight("T-1")))
        assertEquals("Poke", subject(Attention.BadPrice("Poke")))
        assertNull(subject(Attention.UnknownProduct(" ")))
        assertNull(subject(Attention.TotalMismatch(1L, 2L)))
        assertNull(subject(Attention.NoItems))
    }

    @Test
    fun theNoticesOfASignedOrder() {
        val changed =
            webshopOrder(1, hubrise = "accepted", state = webshopState(1, "signed_n", attention = listOf(Attention.ChangedAfterSigning)))

        assertTrue(WebshopRules.changedAfterSigning(changed))
        assertFalse(
            WebshopRules.changedAfterSigning(
                webshopOrder(2, state = webshopState(2, "pending", attention = listOf(Attention.ChangedAfterSigning))),
            ),
        )
        assertEquals(
            "webshop_cancelled_refund",
            WebshopRules.cancelledBannerKey(webshopOrder(3, fiscal = "refund_pending"), isManager = true),
        )
        assertEquals(
            "webshop_manager_needed",
            WebshopRules.cancelledBannerKey(webshopOrder(3, fiscal = "refund_pending"), isManager = false),
        )
        assertEquals(
            "webshop_cancelled_close",
            WebshopRules.cancelledBannerKey(webshopOrder(4, fiscal = "cancel_pending"), isManager = false),
        )
        assertNull(WebshopRules.cancelledBannerKey(webshopOrder(5), isManager = true))
    }

    @Test
    fun thePaymentBadgeSaysPaidOrToCollect() {
        assertEquals(PaymentBadge.PAID, WebshopRules.paymentBadge(webshopOrder(1, fiscal = "signed_n")))
        assertEquals(
            PaymentBadge.PAID,
            WebshopRules.paymentBadge(webshopOrder(2, state = webshopState(2, "pending", paymentMode = "prepaid"))),
        )
        assertEquals(
            PaymentBadge.DUE,
            WebshopRules.paymentBadge(webshopOrder(3, state = webshopState(3, "signed_p", paymentMode = "unpaid"))),
        )
        assertNull(WebshopRules.paymentBadge(webshopOrder(4)))
    }

    @Test
    fun theServiceHasAVueKey() {
        assertEquals("webshop_service_delivery", WebshopRules.serviceLabelKey(webshopOrder(1, service = "delivery")))
        assertEquals("webshop_service_collection", WebshopRules.serviceLabelKey(webshopOrder(1, service = "collection")))
        assertEquals("webshop_service_eat_in", WebshopRules.serviceLabelKey(webshopOrder(1, service = "eat_in")))
        assertNull(WebshopRules.serviceLabelKey(webshopOrder(1, service = null)))
    }

    @Test
    fun theAddressIsShownOnADeliveryThatHasOne() {
        val address = listOf("Rue Neuve 5", "bte 2", "4000", "Liège")
        val own = webshopOrder(1, source = "Webshop", service = "delivery", address = address)

        assertEquals("Rue Neuve 5 bte 2, 4000 Liège", WebshopRules.deliveryAddress(own))
        assertEquals("Rue Neuve 5 bte 2, 4000 Liège", WebshopRules.deliveryAddress(own.copy(source = "ubereats")))
        assertNull(WebshopRules.deliveryAddress(webshopOrder(4, source = "ubereats", service = "delivery")))
        assertNull(WebshopRules.deliveryAddress(own.copy(serviceType = "collection")))
        assertNull(WebshopRules.deliveryAddress(webshopOrder(2, source = "Webshop", service = "delivery")))
        assertEquals(
            "4000 Liège",
            WebshopRules.deliveryAddress(
                webshopOrder(3, source = "Webshop", service = "delivery", address = listOf(null, " ", "4000", "Liège")),
            ),
        )
    }

    @Test
    fun onlyTheRestaurantsOwnDriverGoesThroughOutForDelivery() {
        val address = listOf("Rue Neuve 5", null, "4000", "Liège")

        fun action(
            source: String,
            service: String,
            address: List<String?> = listOf(null, null, null, null),
        ) = WebshopRules.nextAction(
            webshopOrder(1, hubrise = "awaiting_collection", fiscal = "signed_n", source = source, service = service, address = address),
            isManager = false,
        )

        assertEquals(PrimaryAction.OUT_FOR_DELIVERY, action("Webshop", "delivery"))
        assertEquals(PrimaryAction.OUT_FOR_DELIVERY, action("ubereats", "delivery", address))
        assertEquals(PrimaryAction.COMPLETE, action("ubereats", "delivery"))
        assertEquals(PrimaryAction.COMPLETE, action("ubereats", "collection", address))
    }

    @Test
    fun anUnansweredOrderIsLateAfterFiveMinutes() {
        val now = Instant.parse("2026-10-09T10:30:00Z")
        val fresh = webshopOrder(1, createdAt = "2026-10-09T10:26:00Z")
        val old = webshopOrder(2, createdAt = "2026-10-09T10:25:00Z")
        val signed = webshopOrder(3, hubrise = "accepted", fiscal = "signed_n", createdAt = "2026-10-09T09:00:00Z")

        assertEquals(4L, WebshopRules.waitingMinutes(fresh, now))
        assertFalse(WebshopRules.isLate(fresh, now))
        assertTrue(WebshopRules.isLate(old, now))
        assertFalse(WebshopRules.isLate(signed, now))
        assertNull(WebshopRules.waitingMinutes(fresh.copy(createdAt = "later"), now))
        assertEquals(0L, WebshopRules.waitingMinutes(fresh.copy(createdAt = "2026-10-09T11:00:00Z"), now))
    }

    @Test
    fun theKeyTimeIsTheOneThatMattersForTheColumn() {
        val now = Instant.parse("2026-10-09T10:30:00Z")
        val waiting = webshopOrder(1, createdAt = "2026-10-09T10:20:00Z")
        val kitchen = webshopOrder(2, hubrise = "accepted", fiscal = "signed_n", confirmed = "2026-10-09T10:45:00Z")
        val ready = webshopOrder(3, hubrise = "awaiting_collection", fiscal = "signed_n", confirmed = "2026-10-09T10:40:00Z")
        val delivery = webshopOrder(4, hubrise = "in_delivery", fiscal = "signed_n")
        val rejected = webshopOrder(5, hubrise = "rejected", fiscal = "rejected")

        assertEquals(KeyTime.Waiting(10L, late = true), WebshopRules.keyTime(waiting, now))
        assertEquals(KeyTime.ReadyAt("12:45", Pace.OnTime), WebshopRules.keyTime(kitchen, now))
        assertEquals(KeyTime.Ready("12:40", Pace.OnTime), WebshopRules.keyTime(ready, now))
        assertEquals(KeyTime.InDelivery, WebshopRules.keyTime(delivery, now))
        assertEquals(KeyTime.Finished("webshop_status_rejected"), WebshopRules.keyTime(rejected, now))
        assertNull(WebshopRules.keyTime(kitchen.copy(confirmedTime = null), now))
        assertNull(WebshopRules.keyTime(waiting.copy(createdAt = "?"), now))
    }

    @Test
    fun theOrderNumberIsTheOneTheCustomerKnows() {
        assertEquals("#4821", WebshopRules.orderNumber(webshopOrder(1, number = "4821")))
        assertEquals("#A7", WebshopRules.orderNumber(webshopOrder(1, number = "#A7")))
        assertNull(WebshopRules.orderNumber(webshopOrder(1)))
    }

    @Test
    fun theRequestedTimeShowsUntilTheOrderIsAnswered() {
        val now = Instant.parse("2026-10-09T10:30:00Z")
        val scheduled = webshopOrder(1, requested = "2026-10-09T17:30:00Z")

        assertEquals("19:30", WebshopRules.requestedTime(scheduled, now))
        assertEquals("10/10 19:30", WebshopRules.requestedTime(scheduled.copy(requestedTime = "2026-10-10T17:30:00Z"), now))
        // 22:30 UTC is already tomorrow in Brussels.
        assertEquals("10/10 00:30", WebshopRules.requestedTime(scheduled.copy(requestedTime = "2026-10-09T22:30:00Z"), now))
        assertNull(WebshopRules.requestedTime(webshopOrder(1), now))
        assertNull(WebshopRules.requestedTime(scheduled.copy(requestedTime = "soon"), now))
        val accepted = webshopOrder(2, hubrise = "accepted", fiscal = "signed_n", requested = "2026-10-09T17:30:00Z")
        assertNull(WebshopRules.requestedTime(accepted, now))
    }

    @Test
    fun theOutcomeOfAFinishedOrderHasAVueKey() {
        assertEquals("webshop_status_refunded", WebshopRules.doneLabelKey(webshopOrder(1, hubrise = "cancelled", fiscal = "refunded")))
        assertEquals("webshop_status_rejected", WebshopRules.doneLabelKey(webshopOrder(2, hubrise = "rejected", fiscal = "signed_n")))
        assertEquals("webshop_status_cancelled", WebshopRules.doneLabelKey(webshopOrder(3, hubrise = "cancelled", fiscal = "signed_n")))
        assertEquals("webshop_status_completed", WebshopRules.doneLabelKey(webshopOrder(4, hubrise = "completed", fiscal = "signed_n")))
    }

    @Test
    fun thePromisedTimesAreShownInBrusselsTimeWithTheirDayWhenNotToday() {
        val now = Instant.parse("2026-10-09T10:30:00Z")
        val order = webshopOrder(1, hubrise = "accepted", fiscal = "signed_n", confirmed = "2026-10-09T10:45:00Z")

        assertEquals("12:45", WebshopRules.confirmedClock(order, now))
        assertEquals("10/10 12:45", WebshopRules.confirmedClock(order.copy(confirmedTime = "2026-10-10T10:45:00Z"), now))
        assertNull(WebshopRules.confirmedClock(order.copy(confirmedTime = null), now))
        assertNull(WebshopRules.confirmedClock(order.copy(confirmedTime = "soon"), now))
        assertEquals("13:00", WebshopRules.delayClock(order, 15, now))
        // A promised time already past: the delay counts from now.
        assertEquals("12:45", WebshopRules.delayClock(order.copy(confirmedTime = "2026-10-09T09:00:00Z"), 15, now))
    }

    @Test
    fun acceptPromisesThirtyMinutesFortyWithOurDriverOrThePlatformsOwnTime() {
        val now = Instant.parse("2026-10-09T10:30:00Z")

        assertEquals("13:00", WebshopRules.acceptClock(webshopOrder(1), now))
        assertEquals("13:10", WebshopRules.acceptClock(webshopOrder(2, source = "Webshop", service = "delivery"), now))
        assertEquals("14:15", WebshopRules.acceptClock(webshopOrder(3, confirmed = "2026-10-09T12:15:00Z"), now))
        assertNull(WebshopRules.acceptClock(webshopOrder(4, confirmed = "soon"), now))
    }

    // ── What moves under a finger ─────────────────────────────────

    @Test
    fun theCardsMoveWhenOneLeavesChangesItsButtonOrLandsAboveAnother() {
        val first = webshopOrder(1, createdAt = "2026-10-09T10:20:00Z")
        val second = webshopOrder(2, createdAt = "2026-10-09T10:21:00Z")
        val board = listOf(first, second)

        assertTrue(WebshopRules.cardsMoved(board, listOf(second)))
        assertTrue(WebshopRules.cardsMoved(board, listOf(first.copy(hubriseStatus = "accepted"), second)))
        assertTrue(WebshopRules.cardsMoved(board, board + webshopOrder(3, createdAt = "2026-10-09T10:10:00Z")))
    }

    @Test
    fun anOrderBelowTheOthersOrAFinishedOneMovesNoCard() {
        val board = listOf(webshopOrder(1, createdAt = "2026-10-09T10:20:00Z"))

        assertFalse(WebshopRules.cardsMoved(board, board))
        assertFalse(WebshopRules.cardsMoved(board, board + webshopOrder(2, createdAt = "2026-10-09T10:21:00Z")))
        assertFalse(WebshopRules.cardsMoved(board, board + webshopOrder(3, hubrise = "completed", fiscal = "signed_n")))
    }
}
