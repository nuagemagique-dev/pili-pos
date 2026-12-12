@file:Suppress("MatchingDeclarationName")

package dev.nuagemagique.pilipos.feature.settings

import dev.nuagemagique.pilipos.engine.DisposableEngine
import io.mockk.coEvery
import uniffi.pos_ffi.Backlog
import uniffi.pos_ffi.CatalogExportOutcome
import uniffi.pos_ffi.CatalogIssue
import uniffi.pos_ffi.Channel
import uniffi.pos_ffi.OnlineOrdersStatus
import uniffi.pos_ffi.PiliApiHealth

/** The pili-api link as `online_orders_status` answers it; each argument is one field a test changes. */
@Suppress("LongParameterList") // One defaulted parameter per field the tests change.
internal fun onlineStatus(
    configured: Boolean = true,
    authError: Boolean = false,
    lastOkAt: String? = "2026-12-12T10:00:00Z",
    lastError: String? = null,
    catalogExportedAt: String? = null,
    catalogExportError: String? = null,
    pending: Long = 0L,
    parked: Long = 0L,
    outboxError: String? = null,
    failedOrders: Long = 0L,
    staleOrders: Long = 0L,
): OnlineOrdersStatus =
    OnlineOrdersStatus(
        configured = configured,
        authError = authError,
        sync =
            PiliApiHealth(
                orderSeq = 0L,
                lastOkAt = lastOkAt,
                lastError = lastError,
                authErrorAt = if (authError) "2026-12-12T10:00:00Z" else null,
                catalogExportedAt = catalogExportedAt,
                catalogVersion = null,
                catalogExportError = catalogExportError,
            ),
        outbox = Backlog(pending = pending, parked = parked),
        outboxError = outboxError,
        failedOrders = failedOrders,
        staleOrders = staleOrders,
    )

internal fun exportOutcome(issues: List<CatalogIssue> = emptyList()): CatalogExportOutcome =
    CatalogExportOutcome(
        catalogVersion = "v1",
        categories = 2L,
        products = 5L,
        issues = issues,
        issueCount = issues.size.toLong(),
        publish = null,
    )

internal fun channel(
    name: String = "Deliveroo",
    kind: String = ChannelKind.PLATFORM,
    payment: String = ChannelPayment.APP,
    charge: String = ChargePolicy.EXCLUDE,
): Channel = Channel(channel = name, kind = kind, paymentType = payment, chargePolicy = charge)

/** Stubs every read the online orders panel makes; a test overrides the one it cares about afterwards. */
internal fun stubHubriseReads(engine: DisposableEngine) {
    coEvery { engine.onlineOrdersStatus() } returns onlineStatus()
    coEvery { engine.hubriseListChannels() } returns listOf(channel())
}
