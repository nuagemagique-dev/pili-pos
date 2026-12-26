package dev.nuagemagique.pilipos.feature.tables

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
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
import java.time.Instant

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class TablesContentTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val tapped = mutableListOf<String>()

    private val callbacks =
        TablesCallbacks(
            onTable = { tapped += "table:${it.tableNumber}" },
            onTakeaway = { tapped += "takeaway:${it.orderId}" },
            onNewTakeaway = { tapped += "new" },
            onToggleMove = { tapped += "toggle" },
        )

    // 10:30 UTC is 12:30 in Brussels in October.
    private val now = Instant.parse("2026-10-09T10:30:00Z")

    private val base =
        TablesUiState(
            tables =
                listOf(
                    table(1),
                    table(2, orderId = 40, lines = 3, totalCents = 2_550, openedAt = "2026-10-09 10:00:00"),
                    table(3, orderId = 41, lines = 1, totalCents = 123_456, openedAt = null, preBill = true),
                ),
            takeaways = listOf(takeaway(50, lines = 2, totalCents = 1_800, createdAt = "2026-10-09 10:05:00")),
            now = now,
            signedIn = true,
            loaded = true,
        )

    private fun show(state: TablesUiState) {
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) { TablesContent(state, callbacks) }
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun aFreeTableShowsItsNumberAndTheFreeLabelWithoutATotal() {
        show(base)

        compose.onNodeWithTag("table_1").assertIsDisplayed()
        compose.onNodeWithTag("table_1_total", useUnmergedTree = true).assertDoesNotExist()
        compose.onNodeWithTag("table_1_bill", useUnmergedTree = true).assertDoesNotExist()
    }

    @Test
    fun anOccupiedTableShowsTheEnginesAmountItsLinesAndTheMinutesOpen() {
        show(base)

        compose.onNodeWithTag("table_2_total", useUnmergedTree = true).assertTextEquals("25,50 €")
        compose.onNodeWithTag("table_2_meta", useUnmergedTree = true).assertTextEquals("3 art.")
        compose.onNodeWithTag("table_2_wait", useUnmergedTree = true).assertTextEquals("30 min")
    }

    @Test
    fun anOccupiedTableWithoutAnOpeningTimeShowsNoMinutesAndLargeAmountsAreGrouped() {
        show(base)

        compose.onNodeWithTag("table_3_total", useUnmergedTree = true).assertTextEquals("1 234,56 €")
        compose.onNodeWithTag("table_3_meta", useUnmergedTree = true).assertTextEquals("1 art.")
        compose.onNodeWithTag("table_3_wait", useUnmergedTree = true).assertDoesNotExist()
    }

    @Test
    fun aTableThatWaitsAsLongAsTheLimitIsMarkedLate() {
        show(base.copy(tableWaitMinutes = 30))

        compose.onNodeWithTag("table_2_wait_late", useUnmergedTree = true).assertTextEquals("30 min")
    }

    @Test
    fun aTableUnderTheLimitOrWithTheLimitOffIsNotLate() {
        show(base.copy(tableWaitMinutes = 31))

        compose.onNodeWithTag("table_2_wait", useUnmergedTree = true).assertTextEquals("30 min")
        assertTrue(waitedLong(minutes = 30, limit = 30))
        assertFalse(waitedLong(minutes = 29, limit = 30))
        assertFalse(waitedLong(minutes = 500, limit = 0))
    }

    @Test
    fun theWaitAndALargeAmountStayInsideTheirCard() {
        val large = table(2, orderId = 40, lines = 12, totalCents = 123_456, openedAt = "2026-10-09 08:40:00", preBill = true, covers = 12)
        show(base.copy(tables = listOf(large)))

        val card = compose.onNodeWithTag("table_2").getUnclippedBoundsInRoot()
        listOf("total", "wait", "meta", "bill").forEach {
            val part = compose.onNodeWithTag("table_2_$it", useUnmergedTree = true).getUnclippedBoundsInRoot()
            assertTrue("$it: $part in $card", part.right <= card.right && part.bottom <= card.bottom && part.bottom - part.top >= 21.dp)
        }
    }

    @Test
    fun aProvisionalBillIsFlaggedOnItsTable() {
        show(base)

        compose.onNodeWithTag("table_3_bill", useUnmergedTree = true).assertIsDisplayed()
    }

    @Test
    fun anOrderWhoseCardWasChargedIsFlaggedOnItsTableAndItsTakeaway() {
        show(base.copy(cardCharged = setOf(40L, 50L)))

        compose.onNodeWithTag("table_2_card", useUnmergedTree = true).assertTextEquals("Carte encaissée")
        compose.onNodeWithTag("table_3_card", useUnmergedTree = true).assertDoesNotExist()
        compose.onNodeWithTag("takeaway_50_card", useUnmergedTree = true).assertTextEquals("Carte encaissée")
    }

    @Test
    fun withNoChargedCardNothingIsFlagged() {
        show(base)

        compose.onNodeWithTag("table_2_card", useUnmergedTree = true).assertDoesNotExist()
        compose.onNodeWithTag("takeaway_50_card", useUnmergedTree = true).assertDoesNotExist()
    }

    @Test
    fun theTakeawayListShowsTheCountTheStartTimeInBrusselsAndTheAmount() {
        show(base)

        compose.onNodeWithTag("takeaways_title").assertTextEquals("À emporter en cours (1)")
        // 10:05 UTC is 12:05 in Brussels.
        compose.onNodeWithTag("takeaway_50").assertIsDisplayed()
        compose.onNodeWithTag("takeaway_50").assertTextContains("12:05", substring = true)
        compose.onNodeWithTag("takeaway_50").assertTextContains("2 art.", substring = true)
        compose.onNodeWithTag("takeaway_50").assertTextContains("18,00 €", substring = true)
    }

    @Test
    fun tappingATableATakeawayAndTheNewTakeawayButtonCallsBack() {
        show(base)

        compose.onNodeWithTag("table_1").performClick()
        compose.onNodeWithTag("table_2").performClick()
        compose.onNodeWithTag("takeaway_50").performClick()
        compose.onNodeWithTag("takeaway_new").performClick()

        assertEquals(listOf("table:1", "table:2", "takeaway:50", "new"), tapped)
    }

    @Test
    fun theNewTakeawayButtonUsesTheLabelOfTheHeader() {
        // One label for the action (UX audit T4): "À emporter" here and in the header's nav button.
        show(base)

        compose.onNodeWithTag("takeaway_new").assertTextEquals("À emporter")
    }

    @Test
    fun withoutAnyTableTheEmptyStateSaysSo() {
        show(base.copy(tables = emptyList(), takeaways = emptyList()))

        compose.onNodeWithTag("tables_none").assertIsDisplayed()
        compose.onNodeWithTag("takeaways_title").assertTextEquals("À emporter en cours (0)")
        compose.onNodeWithTag("takeaway_new").assertIsDisplayed()
    }

    @Test
    fun beforeTheFirstLoadNoEmptyMessageFlashes() {
        show(base.copy(tables = emptyList(), takeaways = emptyList(), loaded = false))

        compose.onNodeWithTag("tables_none").assertDoesNotExist()
    }

    @Test
    fun withNoOperatorTheScreenShowsAnEmptyStateAndNoGrid() {
        show(TablesUiState(signedIn = false))

        compose.onNodeWithTag("tables_empty").assertIsDisplayed()
        compose.onNodeWithTag("tables_grid").assertDoesNotExist()
        compose.onNodeWithTag("takeaway_new").assertDoesNotExist()
    }

    @Test
    fun moreThanTwentyTablesWrapOntoFurtherRowsOfFive() {
        val many = List(23) { table(it + 1) }
        show(base.copy(tables = many))

        compose.onNodeWithTag("table_1").assertIsDisplayed()
        compose.onNodeWithTag("table_5").assertIsDisplayed()
        compose.onNodeWithTag("table_16").assertIsDisplayed()
        compose.onNodeWithTag("table_23").assertExists()
    }

    // ── Moving a table ────────────────────────────────────────────

    @Test
    fun theMoveToggleCallsBackAndTheHintFollowsTheMode() {
        show(base)
        compose.onNodeWithTag("move_toggle").performClick()
        assertEquals(listOf("toggle"), tapped)
        compose.onNodeWithTag("move_hint").assertDoesNotExist()
    }

    @Test
    fun inTheMoveModeTheHintAsksForAnOccupiedTable() {
        show(base.copy(move = MoveState(moving = true)))

        compose.onNodeWithTag("move_hint").assertIsDisplayed()
    }

    @Test
    fun onceTheSourceIsChosenTheHintNamesItAndNoConfirmationIsOffered() {
        val moving = base.copy(move = MoveState(moving = true, source = base.tables[1]))
        show(moving)

        compose.onNodeWithTag("move_hint").assertTextContains("2", substring = true)
        compose.onNodeWithTag("move_confirm").assertDoesNotExist()
        compose.onNodeWithTag("move_validate").assertDoesNotExist()
    }

    @Test
    fun theToggleSaysDeplacer() {
        show(base)

        compose.onNodeWithTag("move_toggle").assertTextEquals("Déplacer")
    }

    @Test
    fun aNumberedTakeawayShowsItsNumberAndItsCustomerInLargeType() {
        show(base.copy(takeaways = listOf(takeaway(50, number = 61, customerName = "Dupont"))))

        compose.onNodeWithTag("takeaway_50_number", useUnmergedTree = true).assertTextEquals("E-61 · Dupont")
    }

    @Test
    fun aNumberedTakeawayWithoutANameShowsTheNumberAlone() {
        show(base.copy(takeaways = listOf(takeaway(50, number = 62))))

        compose.onNodeWithTag("takeaway_50_number", useUnmergedTree = true).assertTextEquals("E-62")
    }

    @Test
    fun aTakeawayPaidOnCollectionIsMarkedWithItsTime() {
        val collect = takeaway(50, number = 61).copy(payOnCollection = true, pickupTime = "19:30")
        show(base.copy(takeaways = listOf(collect, collect.copy(orderId = 51, pickupTime = null), takeaway(52, number = 63))))

        compose.onNodeWithTag("takeaway_50_pickup", useUnmergedTree = true).assertTextEquals("À retirer · 19:30")
        compose.onNodeWithTag("takeaway_51_pickup", useUnmergedTree = true).assertTextEquals("À retirer")
        compose.onNodeWithTag("takeaway_52_pickup", useUnmergedTree = true).assertDoesNotExist()
    }

    @Test
    fun aTakeawayWithoutANumberShowsNoNumberLine() {
        show(base)

        compose.onNodeWithTag("takeaway_50_number", useUnmergedTree = true).assertDoesNotExist()
    }

    // ── Zones, server and covers (UX audit T1, T5) ────────────────

    private val zoned =
        base.copy(
            tables =
                listOf(
                    table(21, zone = "B", zoneName = "Terrasse"),
                    table(1, zone = "A", zoneName = "Salle"),
                    table(2, zone = "A", zoneName = "Salle", orderId = 40, lines = 3, totalCents = 2_550, openedAt = "2026-10-09 10:00:00"),
                    table(9),
                ),
        )

    @Test
    fun aPlanWithZonesListsTheTablesUnderAHeaderPerZoneInOrder() {
        show(zoned)

        compose.onNodeWithTag("zone_A").assertTextEquals("A \u00B7 Salle")
        compose.onNodeWithTag("zone_B").assertTextEquals("B \u00B7 Terrasse")
        compose.onNodeWithTag("zone_other").assertTextEquals("Autres tables")
    }

    @Test
    fun aTableInAZoneIsWrittenWithItsLetterAndOneOutsideAnyZoneIsNot() {
        show(zoned)

        compose.onNodeWithTag("table_2").assertTextContains("A-2", substring = true)
        compose.onNodeWithTag("table_21").assertTextContains("B-21", substring = true)
        compose.onNodeWithTag("table_9").assertTextContains("9", substring = true)
    }

    @Test
    fun aZoneWithoutANameIsHeadedByItsLetterAlone() {
        show(base.copy(tables = listOf(table(1, zone = "A"))))

        compose.onNodeWithTag("zone_A").assertTextEquals("A")
    }

    @Test
    fun aPlanWithoutLettersDrawsNoHeaderAtAll() {
        show(base)

        compose.onNodeWithTag("zone_other").assertDoesNotExist()
        compose.onNodeWithTag("table_1").assertTextContains("1", substring = true)
    }

    @Test
    fun theMoveHintNamesTheSourceTableWithItsZone() {
        val source = table(2, zone = "A", orderId = 40, lines = 1, totalCents = 100)
        show(zoned.copy(move = MoveState(moving = true, source = source)))

        compose.onNodeWithTag("move_hint").assertTextContains("A-2", substring = true)
    }

    @Test
    fun anOccupiedTableShowsTheInitialOfTheServerWhoOpenedIt() {
        show(base.copy(tables = listOf(table(2, orderId = 40, lines = 1, totalCents = 100, openedByInitial = "M"))))

        compose.onNodeWithTag("table_2_server", useUnmergedTree = true).assertTextEquals("M")
    }

    @Test
    fun aTableWithoutAServerInitialShowsNoBadge() {
        show(base)

        compose.onNodeWithTag("table_2_server", useUnmergedTree = true).assertDoesNotExist()
        compose.onNodeWithTag("table_1_server", useUnmergedTree = true).assertDoesNotExist()
    }

    @Test
    fun theCoversAreShownOnTheCardOfAnOccupiedTable() {
        show(
            base.copy(tables = listOf(table(2, orderId = 40, lines = 3, totalCents = 2_550, openedAt = "2026-10-09 10:00:00", covers = 4))),
        )

        compose.onNodeWithTag("table_2_meta", useUnmergedTree = true).assertTextEquals("3 art. \u00B7 4 couv.")
    }

    @Test
    fun withoutCoversTheCardSaysNothingAboutThem() {
        show(base)

        compose.onNodeWithTag("table_2_meta", useUnmergedTree = true).assertTextEquals("3 art.")
    }
}
