@file:Suppress("MatchingDeclarationName")

package dev.nuagemagique.pilipos.handheld

import android.content.Context
import dev.nuagemagique.pilipos.engine.EngineGateway
import dev.nuagemagique.pilipos.engine.EngineHelpers
import dev.nuagemagique.pilipos.engine.HandheldAdminFactory
import dev.nuagemagique.pilipos.feature.settings.SettingsEnv
import dev.nuagemagique.pilipos.feature.settings.admin
import dev.nuagemagique.pilipos.feature.settings.openEngine
import dev.nuagemagique.pilipos.feature.settings.settingsEnv
import dev.nuagemagique.pilipos.feature.settings.settingsFixture
import dev.nuagemagique.pilipos.i18n.MessageCatalog
import dev.nuagemagique.pilipos.ui.feedback.ErrorPresenter
import dev.nuagemagique.pilipos.ui.state.PosSettingsStore
import dev.nuagemagique.pilipos.ui.state.SessionStore
import io.mockk.coEvery
import io.mockk.mockk
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import uniffi.pos_ffi.HandheldAdminInterface
import uniffi.pos_ffi.HandheldPayment
import uniffi.pos_ffi.HandheldPaymentState
import uniffi.pos_ffi.HandheldStatus
import uniffi.pos_ffi.PairedDevice
import uniffi.pos_ffi.User
import java.io.File
import java.time.Instant

/** 24 December 2026, 19:42 in Brussels. */
internal val NOW: Instant = Instant.parse("2026-12-24T18:42:00Z")

internal fun device(
    id: Long,
    name: String = "Salle $id",
    typed: Boolean = false,
    seen: String? = "2026-12-24T18:41:30Z",
    revoked: Boolean = false,
): PairedDevice =
    PairedDevice(
        id = id,
        name = name,
        hardwareId = "VC23446L7012$id",
        typed = typed,
        pairedAt = "2026-12-22 10:00:00",
        lastSeenAt = seen,
        revoked = revoked,
    )

@Suppress("LongParameterList")
internal fun handheldStatus(
    enabled: Boolean = true,
    listening: String? = "192.168.1.20:8743",
    provider: String = PROVIDER_NONE,
    accepted: Boolean = false,
    simulator: Boolean = false,
    devices: List<PairedDevice> = listOf(device(1), device(2, "Terrasse 1", typed = true, seen = "2026-12-24T18:36:00Z")),
    openPayments: Long = 0L,
): HandheldStatus =
    HandheldStatus(
        enabled = enabled,
        listening = listening.takeIf { enabled },
        provider = provider,
        acceptUnvalidated = accepted,
        simulatorBuild = simulator,
        devices = devices,
        openPayments = openPayments,
    )

/** A payment of table A-12, started at 19:40 in Brussels. */
internal fun handheldPayment(
    id: Long = 7,
    state: HandheldPaymentState = HandheldPaymentState.UNKNOWN,
): HandheldPayment =
    HandheldPayment(
        paymentId = id,
        orderId = 70,
        tableLabel = "A-12",
        amountCents = 4_130,
        deviceName = "Terrasse 1",
        userName = "Chen",
        createdAt = "2026-12-24 18:40:00",
        state = state,
        reference = "PILI-7",
        providerReference = "WL-55",
    )

/** A square of [side] modules with some dark ones: not a real code, only something to draw. */
internal fun modules(side: Int = 49): List<List<Boolean>> = List(side) { row -> List(side) { column -> (row * column + row) % 3 == 0 } }

/** The entry point over the stores of [env]. */
internal class TestHandheldEntryPoint(
    private val env: SettingsEnv,
    private val admins: HandheldAdmins,
    private val scope: CoroutineScope,
) : HandheldFeatureEntryPoint {
    override fun admins(): HandheldAdmins = admins

    override fun gateway(): EngineGateway = env.entry.gateway()

    override fun helpers(): EngineHelpers = env.entry.helpers()

    override fun session(): SessionStore = env.session

    override fun settings(): PosSettingsStore = env.settings

    override fun errors(): ErrorPresenter = env.errors

    override fun catalog(): MessageCatalog = env.catalog

    override fun scope(): CoroutineScope = scope
}

/** A page over a mocked administration; [now] is the clock of the page. */
internal class HandheldRig(
    val env: SettingsEnv,
    val admin: HandheldAdminInterface,
    scope: CoroutineScope,
) {
    var now: Instant = NOW
    private val entry = TestHandheldEntryPoint(env, HandheldAdmins(env.entry.gateway(), HandheldAdminFactory { admin }), scope)
    val model = HandheldViewModel(entry) { now }
    val state get() = model.state.value

    /** The French text of [id]. */
    fun text(id: Int): String = env.catalog.text(id, env.settings.language.value)
}

/** The page with [who] logged in and [status] as the engine's first answer. */
@OptIn(ExperimentalCoroutinesApi::class)
internal suspend fun TestScope.handheldRig(
    root: File,
    context: Context,
    who: User? = admin,
    status: HandheldStatus = handheldStatus(),
): HandheldRig {
    val f = settingsFixture(root)
    f.natives.qr = modules()
    val env = settingsEnv(f, context)
    openEngine(env)
    if (who != null) with(env) { loginAs(who) }
    val administration = mockk<HandheldAdminInterface>()
    coEvery { administration.status() } returns status
    coEvery { administration.cancelPairing() } returns Unit
    val rig = HandheldRig(env, administration, backgroundScope)
    runCurrent()
    return rig
}
