@file:Suppress("TooManyFunctions") // One pure function per text of the panel, as the script of CatalogSyncPanel.vue.

package dev.nuagemagique.pilipos.feature.settings.menusync

import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.format.formatCents
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import org.json.JSONTokener
import uniffi.pos_ffi.CatalogSyncOutcome
import uniffi.pos_ffi.CatalogSyncStatus
import uniffi.pos_ffi.PublishState
import uniffi.pos_ffi.RefusedChange

/** How often the panel reads the status again while it is shown (`STATUS_REFRESH_MS` of `stores/catalogSync.ts`). */
internal const val STATUS_REFRESH_MS: Long = 30_000L

/** Lifetime of the toast of a failed pass, in milliseconds. */
internal const val SYNC_ERROR_TOAST_MS: Long = 6000L

/** Lifetime of the result toast of a pass, in milliseconds. */
internal const val SYNC_RESULT_TOAST_MS: Long = 4000L

/** The error code of a network failure: the panel says it in the menu's own words. */
internal const val UNREACHABLE: String = "hubrise_unreachable"

/** What the menu sync panel says, in one word (`SyncState` of `stores/catalogSync.ts`). */
internal enum class SyncState { Off, Auth, Offline, Held, Error, First, Pending, Ok }

/** The panel's state from the engine's status (`syncStateOf`), in the order of the Vue store. */
internal fun syncStateOf(s: CatalogSyncStatus?): SyncState =
    when {
        s == null || !s.configured -> SyncState.Off
        s.error == "hubrise_not_connected" -> SyncState.Auth
        s.error == UNREACHABLE -> SyncState.Offline
        s.error == "catalog_sync_held" -> SyncState.Held
        s.error != null -> SyncState.Error
        s.baseline != "done" -> SyncState.First
        s.pending > 0L -> SyncState.Pending
        else -> SyncState.Ok
    }

/** The coded error a status or an outcome carries, for the error catalog (`codedError`); null when none. */
internal fun codedError(
    error: String?,
    detail: String?,
): String? =
    when {
        error == null -> null
        detail == null -> error
        else -> "$error|detail=${detail.replace('|', '/')}"
    }

/** The text of a menu sync error (`syncErrorText`): the network one in the menu's own words, the rest coded. */
internal fun syncErrorText(
    error: String?,
    detail: String?,
    texts: SyncTexts,
): String? {
    if (error == UNREACHABLE) return texts.text("menu_sync_unreachable", mapOf("detail" to detail.orEmpty()))
    return codedError(error, detail)?.let(texts.describe)
}

/** A toast to show: its text key and values, its kind and its lifetime. */
internal data class SyncToast(
    val key: String,
    val vars: Map<String, Any>,
    val variant: ToastVariant,
    val ttlMs: Long = SYNC_RESULT_TOAST_MS,
)

/**
 * The result toast of a pass that went through (`outcomeToast`): what did not take comes first, then the first
 * sync, then the publish this press asked for (pili-api step 6b).
 */
internal fun outcomeToast(o: CatalogSyncOutcome): SyncToast {
    val refused = o.invalid + o.rejected
    return when {
        refused > 0L -> SyncToast("menu_sync_done_refused", mapOf("count" to refused), ToastVariant.Error)
        o.firstSyncDone -> SyncToast("menu_sync_first_done", emptyMap(), ToastVariant.Success)
        o.publishSkipped == "incomplete" -> SyncToast("menu_sync_publish_skipped_incomplete", emptyMap(), ToastVariant.Error)
        o.publish != null && o.publish?.state != "sending" && o.publish?.state != "failed" ->
            SyncToast("menu_sync_publish_asked", emptyMap(), ToastVariant.Success)
        else -> SyncToast("menu_sync_done", mapOf("sent" to o.sent, "received" to o.received), ToastVariant.Success)
    }
}

/**
 * The texts the panel looks up, so the row formatting stays pure: [text] fills a Vue key, [has] says whether the
 * key exists, [describe] is the error catalog of a coded error string.
 */
internal class SyncTexts(
    val text: (String, Map<String, Any>) -> String,
    val has: (String) -> Boolean,
    val describe: (String) -> String,
) {
    fun text(key: String): String = text(key, emptyMap())
}

/** A key's text when it exists, else [fallback]. */
private fun SyncTexts.textOr(
    key: String,
    fallback: String,
): String = if (has(key)) text(key) else fallback

/** The name of a refused or waiting entry: its name, else `"<entity> · <key>"`. */
internal fun entryName(
    name: String?,
    entity: String,
    key: String,
    texts: SyncTexts,
): String = name ?: "${texts.text("menu_sync_entity_$entity")} · $key"

/** The label of the field of a refused change (`fieldLabel`). */
internal fun fieldLabel(
    c: RefusedChange,
    texts: SyncTexts,
): String {
    val lang = c.field.removePrefix("names.")
    return when {
        c.field == "_create" -> texts.text("menu_sync_field_create")
        c.field.startsWith("names.") -> texts.text("menu_sync_field_names", mapOf("lang" to texts.textOr("menu_ed_lang_$lang", lang)))
        else -> texts.textOr("menu_sync_field_${c.field}", c.field)
    }
}

/** The allergen codes of a JSON list as names. */
private fun allergenNames(
    x: Any?,
    texts: SyncTexts,
): List<String> =
    if (x is JSONArray) {
        (0 until x.length()).mapNotNull { x.opt(it) as? String }.map { texts.textOr("allergen_$it", it) }
    } else {
        emptyList()
    }

/** A declared allergen list as names: "Contient : Poissons, Soja · Traces possibles : Sésame" (`allergensText`). */
private fun allergensText(
    v: Any?,
    texts: SyncTexts,
): String {
    val list = v as? JSONObject
    val contains = allergenNames(list?.opt("contains"), texts)
    val traces = allergenNames(list?.opt("may_contain"), texts)
    val parts = mutableListOf<String>()
    if (contains.isNotEmpty()) parts += "${texts.text("allergens_contains")} : ${contains.joinToString(", ")}"
    if (traces.isNotEmpty()) parts += "${texts.text("allergens_traces")} : ${traces.joinToString(", ")}"
    return when {
        list == null -> "—"
        parts.isEmpty() -> texts.text("allergens_none")
        else -> parts.joinToString(" · ")
    }
}

/** The value of a refused change in plain words (`valueText`); null for a creation. */
internal fun valueText(
    c: RefusedChange,
    texts: SyncTexts,
): String? {
    val raw = c.value ?: return null
    val parsed = runCatching { JSONTokener(raw).nextValue() }
    val v = parsed.getOrNull()
    return when {
        parsed.exceptionOrNull() is JSONException -> raw
        c.field == "allergens" -> allergensText(v, texts)
        c.field == "price_cents" && v is Number -> formatCents(v.toLong())
        v is Boolean -> texts.text(if (v) "menu_sync_yes" else "menu_sync_no")
        v is String -> v
        v == JSONObject.NULL -> "—"
        else -> raw
    }
}

/** A SQLite or RFC 3339 time as `12/12 10:05` in Brussels time. */
internal fun dayTime(at: String): String = PosDateTime.formatTimestamp(at, PosDateTime::formatDayTime)

/** The last publish request in plain words (`publishText`). */
internal fun publishText(
    p: PublishState?,
    texts: SyncTexts,
): String {
    if (p == null) return texts.text("menu_sync_publish_none")
    val why = p.reason ?: p.error ?: "—"
    return when (p.state) {
        "sending" -> texts.text("menu_sync_publish_sending")
        "held" -> texts.text("menu_sync_publish_held", mapOf("reason" to why))
        "published" -> texts.text("menu_sync_publish_published", mapOf("at" to (p.publishedAt?.let(::dayTime) ?: "—")))
        "failed" -> texts.text("menu_sync_publish_failed", mapOf("reason" to why))
        else -> texts.text("menu_sync_publish_queued")
    }
}

/** Everything the menu sync panel draws (`useCatalogSyncStore` of the Vue UI). */
internal data class MenuSyncUiState(
    /** The last status read; null until the first answer. */
    val status: CatalogSyncStatus? = null,
    /** True while "Synchroniser le menu" runs. */
    val syncing: Boolean = false,
    /** The answer of the last press on this screen. */
    val lastOutcome: CatalogSyncOutcome? = null,
    /** Why the status could not be read, as shown; null when the last read went through. */
    val loadError: String? = null,
    /** The status's error as shown (the banner), or null. */
    val errorText: String? = null,
    /** True for a manager: the panel is never created for the others. */
    val isManager: Boolean = false,
) {
    val state: SyncState get() = syncStateOf(status)

    /** Shown to a manager until a status says this installation has no `pili_api` section. */
    val shown: Boolean get() = isManager && (status == null || status.configured)
}
