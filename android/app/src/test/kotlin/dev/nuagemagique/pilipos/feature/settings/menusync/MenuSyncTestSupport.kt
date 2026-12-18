@file:Suppress("MatchingDeclarationName")

package dev.nuagemagique.pilipos.feature.settings.menusync

import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.MessageCatalog
import uniffi.pos_ffi.CatalogSyncOutcome
import uniffi.pos_ffi.CatalogSyncStatus
import uniffi.pos_ffi.PublishState
import uniffi.pos_ffi.RefusedChange
import uniffi.pos_ffi.WaitingEntry

/** The menu sync status as `catalog_sync_status` answers it; each argument is one field a test changes. */
@Suppress("LongParameterList") // One defaulted parameter per field the tests change.
internal fun syncStatus(
    configured: Boolean = true,
    baseline: String = "done",
    pending: Long = 0L,
    lastSyncAt: String? = "2026-12-12 09:05:00",
    error: String? = null,
    errorDetail: String? = null,
    held: Long = 0L,
    rejected: Long = 0L,
    refused: List<RefusedChange> = emptyList(),
    waitingLink: Long = 0L,
    waitingKeys: List<WaitingEntry> = emptyList(),
    publish: PublishState? = null,
): CatalogSyncStatus =
    CatalogSyncStatus(
        configured = configured,
        baseline = baseline,
        pending = pending,
        lastSyncAt = lastSyncAt,
        error = error,
        errorDetail = errorDetail,
        held = held,
        rejected = rejected,
        refused = refused,
        waitingLink = waitingLink,
        waitingKeys = waitingKeys,
        publish = publish,
    )

/** The answer of one `sync_catalog_now` pass. */
@Suppress("LongParameterList")
internal fun syncOutcome(
    sent: Long = 3L,
    received: Long = 2L,
    invalid: Long = 0L,
    rejected: Long = 0L,
    firstSyncDone: Boolean = false,
    publish: PublishState? = null,
    publishSkipped: String? = null,
    error: String? = null,
    errorDetail: String? = null,
): CatalogSyncOutcome =
    CatalogSyncOutcome(
        baselineSent = false,
        sent = sent,
        appliedRemote = sent,
        superseded = 0L,
        invalid = invalid,
        received = received,
        appliedLocal = received,
        keptLocal = 0L,
        held = 0L,
        rejected = rejected,
        pending = 0L,
        snapshotApplied = false,
        snapshotKeptLocal = 0L,
        snapshotPushedCreates = 0L,
        waitingLink = 0L,
        publish = publish,
        publishSkipped = publishSkipped,
        baseline = "done",
        firstSyncDone = firstSyncDone,
        error = error,
        errorDetail = errorDetail,
    )

internal fun publishState(
    state: String = "queued",
    reason: String? = null,
    error: String? = null,
    publishedAt: String? = null,
): PublishState =
    PublishState(
        requestId = "req-1",
        requestedBy = "Alice Dupont",
        requestedAt = "2026-12-12 09:05:00",
        state = state,
        reason = reason,
        publishId = null,
        changesVersion = null,
        publishedAt = publishedAt,
        error = error,
        errorCode = null,
        checkedAt = null,
    )

@Suppress("LongParameterList")
internal fun refused(
    origin: String = "dashboard",
    entity: String = "item",
    key: String = "pos-i13",
    name: String? = "Maki saumon",
    field: String = "vat_eat_in",
    value: String? = "\"E\"",
    outcome: String = "invalid",
    reason: String? = "vat_code: E",
    at: String? = "2026-12-12 09:05:00",
): RefusedChange = RefusedChange(origin, entity, key, name, field, value, outcome, reason, at)

/** The texts of [catalog] in French, the error catalog standing for itself. */
internal fun frenchTexts(catalog: MessageCatalog): SyncTexts =
    SyncTexts(
        text = { key, vars -> catalog.text(key, AppLanguage.FR, vars) },
        has = catalog::has,
        describe = { "described:$it" },
    )
