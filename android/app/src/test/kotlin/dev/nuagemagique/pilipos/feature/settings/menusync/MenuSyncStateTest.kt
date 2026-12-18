package dev.nuagemagique.pilipos.feature.settings.menusync

import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** The pure rules of the menu sync panel, the cases of `ui/src/stores/catalogSync.test.ts` and of the Vue panel. */
@RunWith(RobolectricTestRunner::class)
class MenuSyncStateTest {
    private val texts = frenchTexts(I18nTestSupport.catalog())

    @Test
    fun offWithoutAStatusOrAPiliApiSection() {
        assertEquals(SyncState.Off, syncStateOf(null))
        assertEquals(SyncState.Off, syncStateOf(syncStatus(configured = false, pending = 3L)))
    }

    @Test
    fun aRefusedTokenComesBeforeAnythingElse() {
        assertEquals(SyncState.Auth, syncStateOf(syncStatus(error = "hubrise_not_connected", pending = 2L)))
    }

    @Test
    fun anUnreachableServerIsOfflinePendingChangesOrNot() {
        assertEquals(SyncState.Offline, syncStateOf(syncStatus(error = "hubrise_unreachable", pending = 3L)))
        assertEquals(SyncState.Offline, syncStateOf(syncStatus(error = "hubrise_unreachable")))
    }

    @Test
    fun aHeldSyncIsNotARefusedOrFailedOne() {
        assertEquals(SyncState.Held, syncStateOf(syncStatus(error = "catalog_sync_held", pending = 1L)))
        assertEquals(SyncState.Error, syncStateOf(syncStatus(error = "catalog_sync_refused")))
        assertEquals(SyncState.Error, syncStateOf(syncStatus(error = "catalog_sync_failed")))
    }

    @Test
    fun theFirstSyncThenWhatWaitsThenUpToDate() {
        assertEquals(SyncState.First, syncStateOf(syncStatus(baseline = "none")))
        assertEquals(SyncState.First, syncStateOf(syncStatus(baseline = "pending_pull", pending = 1L)))
        assertEquals(SyncState.Pending, syncStateOf(syncStatus(pending = 3L)))
        assertEquals(SyncState.Ok, syncStateOf(syncStatus()))
    }

    @Test
    fun theCodedErrorCarriesTheDetailWithoutItsBars() {
        assertNull(codedError(null, "x"))
        assertEquals("catalog_sync_failed", codedError("catalog_sync_failed", null))
        assertEquals("catalog_sync_refused|detail=HTTP 422 / bad", codedError("catalog_sync_refused", "HTTP 422 | bad"))
    }

    @Test
    fun theNetworkErrorIsInTheMenusOwnWords() {
        val text = syncErrorText("hubrise_unreachable", "timeout", texts)!!
        assertTrue(text.contains("timeout"))
        assertFalse(text.contains("commandes"))
        assertEquals("described:catalog_sync_held|detail=429", syncErrorText("catalog_sync_held", "429", texts))
        assertNull(syncErrorText(null, null, texts))
    }

    @Test
    fun theToastSaysWhatDidNotTakeFirstThenTheFirstSyncThenThePublish() {
        assertEquals(
            SyncToast("menu_sync_done_refused", mapOf("count" to 3L), ToastVariant.Error),
            outcomeToast(syncOutcome(invalid = 1L, rejected = 2L, firstSyncDone = true)),
        )
        assertEquals("menu_sync_first_done", outcomeToast(syncOutcome(firstSyncDone = true)).key)
        assertEquals(ToastVariant.Success, outcomeToast(syncOutcome(firstSyncDone = true)).variant)
        val skipped = outcomeToast(syncOutcome(publishSkipped = "incomplete"))
        assertEquals("menu_sync_publish_skipped_incomplete" to ToastVariant.Error, skipped.key to skipped.variant)
        assertEquals("menu_sync_publish_asked", outcomeToast(syncOutcome(publish = publishState("queued"))).key)
        assertEquals("menu_sync_done", outcomeToast(syncOutcome(publish = publishState("failed"))).key)
        assertEquals("menu_sync_done", outcomeToast(syncOutcome(publish = publishState("sending"))).key)
        assertEquals(mapOf<String, Any>("sent" to 3L, "received" to 2L), outcomeToast(syncOutcome()).vars)
    }

    @Test
    fun aRefusedRowInPlainWords() {
        val vat = refused()
        assertEquals("Maki saumon", entryName(vat.name, vat.entity, vat.key, texts))
        assertEquals("TVA sur place", fieldLabel(vat, texts))
        assertEquals("E", valueText(vat, texts))
        val price = refused(name = null, field = "price_cents", value = "1250", origin = "pos", outcome = "superseded", reason = null)
        assertEquals("Produit · pos-i13", entryName(price.name, price.entity, price.key, texts))
        assertEquals("prix", fieldLabel(price, texts))
        assertEquals("12,50", valueText(price, texts))
    }

    @Test
    fun valuesFieldsAndAllergens() {
        assertEquals("Oui", valueText(refused(field = "active", value = "true"), texts))
        assertEquals("Non", valueText(refused(field = "active", value = "false"), texts))
        assertEquals("—", valueText(refused(field = "code", value = "null"), texts))
        assertNull(valueText(refused(field = "_create", value = null), texts))
        assertEquals("nouvel élément", fieldLabel(refused(field = "_create"), texts))
        assertEquals("nom (chinois)", fieldLabel(refused(field = "names.zh"), texts))
        assertEquals("nom (xx)", fieldLabel(refused(field = "names.xx"), texts))
        assertEquals("mystery", fieldLabel(refused(field = "mystery"), texts))
        val allergens =
            valueText(
                refused(field = "allergens", value = """{"contains":["fish","soybeans"],"may_contain":["sesame"]}"""),
                texts,
            )!!
        assertEquals("Contient : Poissons, Soja · Traces possibles : Sésame", allergens)
        assertEquals(
            texts.text("allergens_none"),
            valueText(refused(field = "allergens", value = """{"contains":[],"may_contain":[]}"""), texts),
        )
    }

    @Test
    fun thePublishInPlainWords() {
        assertEquals(texts.text("menu_sync_publish_none"), publishText(null, texts))
        assertEquals(texts.text("menu_sync_publish_queued"), publishText(publishState("queued"), texts))
        assertTrue(publishText(publishState("held", reason = "menu_incomplete"), texts).contains("menu_incomplete"))
        assertTrue(publishText(publishState("failed", error = "boom"), texts).contains("boom"))
        assertTrue(publishText(publishState("published", publishedAt = "2026-12-12T09:05:00Z"), texts).contains("12/12 10:05"))
    }

    @Test
    fun shownToAManagerUntilAStatusSaysNotConfigured() {
        assertTrue(MenuSyncUiState(isManager = true).shown)
        assertTrue(MenuSyncUiState(isManager = true, status = syncStatus()).shown)
        assertFalse(MenuSyncUiState(isManager = true, status = syncStatus(configured = false)).shown)
        assertFalse(MenuSyncUiState(isManager = false).shown)
    }
}
