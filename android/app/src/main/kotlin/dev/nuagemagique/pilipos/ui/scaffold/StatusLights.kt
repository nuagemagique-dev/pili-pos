package dev.nuagemagique.pilipos.ui.scaffold

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.engine.EngineGateway
import dev.nuagemagique.pilipos.ui.fdm.FdmUiState
import dev.nuagemagique.pilipos.ui.state.EftPhase
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliColors
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import timber.log.Timber
import uniffi.pos_ffi.FailedSlip
import uniffi.pos_ffi.FdmSeverity
import uniffi.pos_ffi.NetworkDevice
import uniffi.pos_ffi.NetworkDeviceState
import uniffi.pos_ffi.OnlineOrdersStatus
import uniffi.pos_ffi.PaymentTerminalStatus
import uniffi.pos_ffi.ScaleStatus
import uniffi.pos_ffi.SlipOutcome
import java.time.Clock
import java.time.Instant

/** How often the two printers and the linked card terminal are checked, in milliseconds (30 s in `StatusLights.vue`). */
internal const val PRINTER_POLL_MS: Long = 30_000L

/**
 * How often the kitchen printing switch is read, in milliseconds: a database read, so the light goes away a moment
 * after the switch is turned off in Settings instead of at the next printer check.
 */
internal const val KITCHEN_SWITCH_POLL_MS: Long = 2_000L

/** How often HubRise is checked, in milliseconds (60 s in `StatusLights.vue`). */
internal const val HUBRISE_POLL_MS: Long = 60_000L

/** How often an open status sheet reads what the search found, in milliseconds: from the engine's memory. */
internal const val NETWORK_POLL_MS: Long = 2_000L

/** Length of the one-shot pulse of the FDM dot when it degrades, in milliseconds (180 ms in `StatusLights.vue`). */
private const val PULSE_MS = 180L

private const val PULSE_SCALE = 1.6f
private const val NONE_ALPHA = 0.4f

/** The dot: 14 dp (2.5 mm on the D3 PRO), readable at a glance (UX review 2026-12-18 section 13.5). */
private val DotSize = 14.dp

/** Hit area of a light: 56 dp even though the dot is 14 dp (UX audit L2, UX review 2026-12-18). */
private val LightHitSize = 56.dp

/** The colour of a device light (UX guide section 8.1): green is OK, amber a warning, red an error, grey unknown. */
internal enum class LightState {
    OK,
    WARN,
    ERR,
    NONE,
}

/** The FDM light follows the engine's reading: blocking is red, a warning or a missing connection is amber. */
internal fun fdmLight(state: FdmUiState): LightState =
    when {
        state.severity == FdmSeverity.BLOCKING -> LightState.ERR
        state.severity == FdmSeverity.WARNING || !state.connected -> LightState.WARN
        else -> LightState.OK
    }

/**
 * `onlineOrdersLight` of `StatusLights.vue`. Red: pili-api refuses the token, an update was refused (parked), or an
 * order could not be read. Amber: the last pull failed, online orders waiting over 5 minutes, or updates waiting after
 * a failed send. Null (no light): no pili-api set up.
 */
internal fun hubriseLight(status: OnlineOrdersStatus): LightState? =
    when {
        !status.configured -> null
        status.authError || status.outbox.parked > 0L || status.failedOrders > 0L -> LightState.ERR
        status.sync.lastError != null ||
            status.staleOrders > 0L ||
            (status.outbox.pending > 0L && status.outboxError != null) -> LightState.WARN
        else -> LightState.OK
    }

/**
 * The light of the linked card terminal (`terminalLight` of `StatusLights.vue`), or null when none is configured: green
 * when it answers, amber while a payment runs on it (it was not probed), red when it does not answer. [detail] is the
 * tooltip of the Vue light.
 */
internal data class TerminalLight(
    val state: LightState,
    val detail: String?,
)

internal fun terminalLight(status: PaymentTerminalStatus): TerminalLight? =
    when {
        !status.configured -> null
        status.busy -> TerminalLight(LightState.WARN, null)
        status.connected -> TerminalLight(LightState.OK, null)
        else -> TerminalLight(LightState.ERR, status.detail)
    }

/**
 * The light of the scale (`scaleLight` of `StatusLights.vue`), or null when none is configured: red when its software
 * check was refused (no weighing can pass) or when it does not answer, amber during a weighing, green otherwise.
 */
internal data class ScaleLight(
    val state: LightState,
    val descriptionKey: String,
)

internal fun scaleLight(status: ScaleStatus): ScaleLight? =
    when {
        !status.configured -> null
        status.check == "refused" || status.check == "no_values" -> ScaleLight(LightState.ERR, "scale_check_refused")
        status.busy -> ScaleLight(LightState.WARN, "scale_busy")
        status.connected -> ScaleLight(LightState.OK, "check_connected")
        else -> ScaleLight(LightState.ERR, "check_unreachable")
    }

/** What the lights ask of the engine; the seam of the tests. A failure of any call turns its light grey. */
internal interface LightProbe {
    /** True while the engine is ready: the only time the lights are polled. */
    val ready: StateFlow<Boolean>

    /** True or false when the ticket printer answers or not (`check_printer`), null when none is configured. */
    suspend fun ticketPrinter(): Boolean?

    /** True or false when the kitchen printer answers or not, null when none is configured (`check_kitchen_printer`). */
    suspend fun kitchenPrinter(): Boolean?

    /** False when a manager switched the kitchen printing off (`get_kitchen_printing`): the light is left out. */
    suspend fun kitchenPrinting(): Boolean = true

    /** The printers of the settings list that do not answer, by name (`check_slip_printers`). */
    suspend fun printersDown(): List<String> = emptyList()

    /** The bar / kitchen slips that did not come out (`list_failed_slips`). */
    suspend fun failedSlips(): List<FailedSlip> = emptyList()

    /** Prints a failed slip again (`reprint_failed_slip`). */
    suspend fun reprint(id: Long): SlipOutcome = SlipOutcome.NOTHING_TO_PRINT

    /** Takes a failed slip off the list (`dismiss_failed_slip`). */
    suspend fun dismiss(id: Long) = Unit

    /** The health of the online orders link (`online_orders_status`). */
    suspend fun hubrise(): OnlineOrdersStatus

    /** Whether the linked card terminal answers; it charges nothing (`check_payment_terminal`). */
    suspend fun paymentTerminal(): PaymentTerminalStatus

    /** How the scale is doing (`get_scale_status`). */
    suspend fun scale(): ScaleStatus

    /** The devices with their addresses and what the search found for the lost ones (`get_network_devices`). */
    suspend fun networkDevices(): List<NetworkDevice> = emptyList()

    /** Uses the device found at [address] for [role] (`use_network_device`). */
    suspend fun useNetworkDevice(
        role: String,
        address: String,
    ): List<NetworkDevice> = emptyList()

    /** Looks for the lost devices again within 30 s (`search_network_devices`). */
    suspend fun searchNetworkDevices() = Unit
}

/** The light and the sheet of a device of `get_network_devices`, by its role. */
internal fun sheetKeyOf(role: String): String =
    when (role) {
        "printer" -> "ticket"
        "payment_terminal" -> "terminal"
        "fdm", "scale" -> role
        // `kitchen_printer`, `slip_printer:<id>`.
        else -> "kitchen"
    }

/** `check_printer` answers false without a printer too: null tells a till that has none from one that is down. */
internal suspend fun ticketPrinterAnswer(gateway: EngineGateway): Boolean? =
    gateway.call { engine -> if (engine.getSettings().printerAddress.isNullOrBlank()) null else engine.checkPrinter() }

/** The [LightProbe] of the running app: every question is one engine command through the gateway. */
internal class GatewayLightProbe(
    private val gateway: EngineGateway,
) : LightProbe {
    override val ready: StateFlow<Boolean> get() = gateway.ready

    override suspend fun ticketPrinter(): Boolean? = ticketPrinterAnswer(gateway)

    override suspend fun kitchenPrinter(): Boolean? = gateway.call { engine -> engine.checkKitchenPrinter() }

    override suspend fun kitchenPrinting(): Boolean = gateway.call { engine -> engine.getKitchenPrinting() }

    override suspend fun printersDown(): List<String> =
        gateway.call { engine -> engine.checkSlipPrinters().filterNot { it.connected }.map { it.name } }

    override suspend fun failedSlips(): List<FailedSlip> = gateway.call { engine -> engine.listFailedSlips() }

    override suspend fun reprint(id: Long): SlipOutcome = gateway.call { engine -> engine.reprintFailedSlip(id) }

    override suspend fun dismiss(id: Long) = gateway.call { engine -> engine.dismissFailedSlip(id) }

    override suspend fun hubrise(): OnlineOrdersStatus = gateway.call { engine -> engine.onlineOrdersStatus() }

    override suspend fun paymentTerminal(): PaymentTerminalStatus = gateway.call { engine -> engine.checkPaymentTerminal() }

    override suspend fun scale(): ScaleStatus = gateway.call { engine -> engine.getScaleStatus() }

    override suspend fun networkDevices(): List<NetworkDevice> = gateway.call { engine -> engine.getNetworkDevices() }

    override suspend fun useNetworkDevice(
        role: String,
        address: String,
    ): List<NetworkDevice> = gateway.call { engine -> engine.useNetworkDevice(role, address) }

    override suspend fun searchNetworkDevices() = gateway.call { engine -> engine.searchNetworkDevices() }
}

/**
 * The lights of the ticket printer, the kitchen printer, the card terminal and HubRise, and the loops that keep them current.
 *
 * Nothing here runs by itself: the loops are suspend functions that [StatusLights] starts with a `LaunchedEffect`
 * only while it is on screen and the engine is ready, so there is no polling with the engine closed or on a
 * screen without a header. Every failure turns the light grey, never an exception. A device that is not configured
 * on this till has no light (null). One instance serves every screen, so a light does not blink at each navigation.
 */
@Suppress("TooManyFunctions") // Poll, check and clear for each of the lights.
internal class DeviceLights(
    private val probe: LightProbe,
    private val clock: Clock = Clock.systemUTC(),
) {
    private val mutableCheckedAt = MutableStateFlow<Map<String, Instant>>(emptyMap())

    /** When each device (`ticket`, `kitchen`, `terminal`, `scale`, `hubrise`) was last checked, for the status sheet. */
    val checkedAt: StateFlow<Map<String, Instant>> = mutableCheckedAt.asStateFlow()

    private fun stamp(key: String) {
        mutableCheckedAt.update { it + (key to clock.instant()) }
    }

    private val mutableTicket = MutableStateFlow<LightState?>(null)
    private val mutableKitchen = MutableStateFlow<LightState?>(null)
    private var kitchenAnswer: LightState? = null
    private var kitchenPrintingOn = true
    private val mutablePrintersDown = MutableStateFlow<List<String>>(emptyList())
    private val mutableFailedSlips = MutableStateFlow<List<FailedSlip>>(emptyList())
    private val mutableHubrise = MutableStateFlow<LightState?>(null)
    private val mutableTerminal = MutableStateFlow<TerminalLight?>(null)
    private val mutableScale = MutableStateFlow<ScaleLight?>(null)
    private val mutableNetwork = MutableStateFlow<List<NetworkDevice>>(emptyList())

    /** True while the engine is ready: the only time the lights are polled. */
    val ready: StateFlow<Boolean> get() = probe.ready

    /** The ticket printer; null (no light) when none is configured. */
    val ticket: StateFlow<LightState?> = mutableTicket.asStateFlow()

    /** The kitchen printer; null (no light) when none is configured or the kitchen printing is switched off. */
    val kitchen: StateFlow<LightState?> = mutableKitchen.asStateFlow()

    /** The printers of the settings list that do not answer, by name, for the reason of the kitchen light. */
    val printersDown: StateFlow<List<String>> = mutablePrintersDown.asStateFlow()

    /** The slips that did not come out, for the sheet of the kitchen light. */
    val failedSlips: StateFlow<List<FailedSlip>> = mutableFailedSlips.asStateFlow()

    /** HubRise; null (no light) when it is not set up. */
    val hubrise: StateFlow<LightState?> = mutableHubrise.asStateFlow()

    /** The linked card terminal; null (no light) when none is configured or the engine did not answer. */
    val terminal: StateFlow<TerminalLight?> = mutableTerminal.asStateFlow()

    /** The scale; null (no light) when none is configured or the engine did not answer. */
    val scale: StateFlow<ScaleLight?> = mutableScale.asStateFlow()

    /** The devices followed on the network, read while a status sheet is open. */
    val network: StateFlow<List<NetworkDevice>> = mutableNetwork.asStateFlow()

    /** Reads the devices of the network every [NETWORK_POLL_MS] until cancelled. */
    suspend fun pollNetwork() {
        while (true) {
            attempt { probe.networkDevices() }.onSuccess { mutableNetwork.value = it }
            delay(NETWORK_POLL_MS)
        }
    }

    /** "Utiliser": false when the device found is not there any more. The light of [key] follows at once. */
    suspend fun useNetworkDevice(
        key: String,
        role: String,
        address: String,
    ): Boolean {
        val used = attempt { probe.useNetworkDevice(role, address) }.onSuccess { mutableNetwork.value = it }
        retry(key)
        return used.isSuccess
    }

    /** Looks for the lost devices of [key] again, when it has one. */
    suspend fun searchNetwork(key: String) {
        if (mutableNetwork.value.any { sheetKeyOf(it.role) == key && it.state != NetworkDeviceState.OK }) {
            attempt { probe.searchNetworkDevices() }
        }
    }

    /** Checks the two printers every [PRINTER_POLL_MS] until cancelled. */
    suspend fun pollPrinters() {
        while (true) {
            checkPrinters()
            delay(PRINTER_POLL_MS)
        }
    }

    /** Reads the kitchen printing switch every [KITCHEN_SWITCH_POLL_MS] until cancelled. */
    suspend fun pollKitchenSwitch() {
        while (true) {
            // A failed read keeps the light: only a clear "off" hides it.
            val on = attempt { probe.kitchenPrinting() }.getOrDefault(true)
            if (!on) {
                mutableKitchen.value = null
            } else if (!kitchenPrintingOn) {
                checkKitchen()
            } else {
                // A list in the engine's memory: a slip that just failed shows within two seconds.
                readFailedSlips()
            }
            kitchenPrintingOn = on
            delay(KITCHEN_SWITCH_POLL_MS)
        }
    }

    /** Checks the card terminal every [PRINTER_POLL_MS] until cancelled (the first check is at once). */
    suspend fun pollTerminal() {
        while (true) {
            checkTerminal()
            delay(PRINTER_POLL_MS)
        }
    }

    /** Checks the scale every [PRINTER_POLL_MS] until cancelled (the first check is at once). */
    suspend fun pollScale() {
        while (true) {
            checkScale()
            delay(PRINTER_POLL_MS)
        }
    }

    /** Checks HubRise every [HUBRISE_POLL_MS] until cancelled. */
    suspend fun pollHubrise() {
        while (true) {
            checkHubrise()
            delay(HUBRISE_POLL_MS)
        }
    }

    /** One check of the ticket and the kitchen printer (`checkPrinters`). */
    suspend fun checkPrinters() {
        checkTicket()
        checkKitchen()
    }

    /** One check of the ticket printer alone (`checkTicket`). */
    suspend fun checkTicket() {
        mutableTicket.value = printerLight(attempt { probe.ticketPrinter() })
        stamp("ticket")
    }

    /** One check of the kitchen printer alone (`checkKitchen`). */
    suspend fun checkKitchen() {
        kitchenAnswer = printerLight(attempt { probe.kitchenPrinter() })
        mutablePrintersDown.value =
            if (kitchenAnswer == LightState.ERR) attempt { probe.printersDown() }.getOrDefault(emptyList()) else emptyList()
        readFailedSlips()
        stamp("kitchen")
    }

    /** Amber while a slip waits to be printed again, even once the printer is back. */
    private suspend fun readFailedSlips() {
        attempt { probe.failedSlips() }.onSuccess { mutableFailedSlips.value = it }
        val waiting = mutableFailedSlips.value.isNotEmpty()
        mutableKitchen.value = if (waiting && kitchenAnswer != LightState.ERR) LightState.WARN else kitchenAnswer
    }

    /** "Réimprimer": false when the printer still does not answer. */
    suspend fun reprint(id: Long): Boolean {
        val outcome = attempt { probe.reprint(id) }.getOrDefault(SlipOutcome.FAILED)
        readFailedSlips()
        return outcome != SlipOutcome.FAILED
    }

    /** Takes a slip off the list. */
    suspend fun dismiss(id: Long) {
        attempt { probe.dismiss(id) }
        readFailedSlips()
    }

    /** Green, red, no light without a printer; grey when the engine did not answer. */
    private fun printerLight(answer: Result<Boolean?>): LightState? =
        answer.fold(
            onSuccess = { reachable -> reachable?.let { if (it) LightState.OK else LightState.ERR } },
            onFailure = { LightState.NONE },
        )

    /** "Réessayer maintenant" of the status sheet: the check of the device [key] again, that one only. */
    suspend fun retry(key: String) {
        when (key) {
            "ticket" -> checkTicket()
            "kitchen" -> checkKitchen()
            "terminal" -> checkTerminal()
            "scale" -> checkScale()
            "hubrise" -> checkHubrise()
        }
    }

    /** One check of the linked card terminal (`checkTerminal`). */
    suspend fun checkTerminal() {
        mutableTerminal.value =
            attempt { probe.paymentTerminal() }.fold(
                onSuccess = ::terminalLight,
                onFailure = { null },
            )
        stamp("terminal")
    }

    /** One check of the scale (`checkScale`). */
    suspend fun checkScale() {
        mutableScale.value =
            attempt { probe.scale() }.fold(
                onSuccess = ::scaleLight,
                onFailure = { null },
            )
        stamp("scale")
    }

    /** One check of HubRise (`checkHubrise`). */
    suspend fun checkHubrise() {
        mutableHubrise.value =
            attempt { probe.hubrise() }.fold(
                onSuccess = ::hubriseLight,
                onFailure = { LightState.NONE },
            )
        stamp("hubrise")
    }

    /** The printers are not known any more (the engine went away). */
    fun clearPrinters() {
        mutableTicket.value = null
        kitchenAnswer = null
        mutableKitchen.value = null
        mutableFailedSlips.value = emptyList()
    }

    /** The terminal is not known any more (the engine went away). */
    fun clearTerminal() {
        mutableTerminal.value = null
    }

    /** The scale is not known any more (the engine went away). */
    fun clearScale() {
        mutableScale.value = null
    }

    /** HubRise is not known any more (the engine went away or HubRise is hidden). */
    fun clearHubrise() {
        mutableHubrise.value = null
    }

    @Suppress("TooGenericExceptionCaught")
    private suspend fun <T> attempt(block: suspend () -> T): Result<T> =
        try {
            Result.success(block())
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Timber.d(e, "Status light check failed")
            Result.failure(e)
        }
}

/**
 * The device lights of the header (`StatusLights.vue`, UX guide section 8.1): the FDM, then the devices configured on
 * this till: ticket printer, kitchen printer, linked card terminal, scale and, while HubRise is visible, HubRise. The printers and the
 * terminal are checked every 30 s and HubRise every 60 s, only while this is composed and the engine is ready. The
 * terminal is also checked when [eftPhase] changes (a payment starts or ends). The FDM dot pulses once (180 ms) when
 * the FDM degrades. Test tags: `status_light_<fdm|ticket|kitchen|terminal|scale|hubrise>` on a light and
 * `status_dot_<name>_<ok|warn|err|none>` on its dot.
 *
 * Each light is a button with a 48 dp hit area (UX audit L2): a tap calls [onOpenDevice] with the device name, and the
 * scaffold opens the [DeviceStatusSheetHost] for it.
 */
@Composable
internal fun StatusLights(
    fdm: FdmUiState,
    lights: DeviceLights,
    hubriseVisible: Boolean,
    modifier: Modifier = Modifier,
    eftPhase: EftPhase = EftPhase.IDLE,
    onOpenDevice: (String) -> Unit = {},
) {
    val ready by lights.ready.collectAsState()
    LaunchedEffect(lights, ready) {
        if (ready) lights.pollPrinters() else lights.clearPrinters()
    }
    LaunchedEffect(lights, ready) {
        if (ready) lights.pollKitchenSwitch()
    }
    LaunchedEffect(lights, ready, eftPhase) {
        if (ready) lights.pollTerminal() else lights.clearTerminal()
    }
    LaunchedEffect(lights, ready) {
        if (ready) lights.pollScale() else lights.clearScale()
    }
    LaunchedEffect(lights, ready, hubriseVisible) {
        if (ready && hubriseVisible) lights.pollHubrise() else lights.clearHubrise()
    }
    val ticket by lights.ticket.collectAsState()
    val kitchen by lights.kitchen.collectAsState()
    val hubrise by lights.hubrise.collectAsState()
    val terminal by lights.terminal.collectAsState()
    val scale by lights.scale.collectAsState()
    val fdmState = fdmLight(fdm)
    Row(
        modifier = modifier.testTag("status_lights"),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceXs),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        StatusLight("fdm", uiText(R.string.ui_common_light_fdm), fdmState, onOpenDevice, pulseOnDegrade = true)
        ticket?.let { StatusLight("ticket", vueText("status_printer"), it, onOpenDevice) }
        kitchen?.let { StatusLight("kitchen", vueText("status_kitchen"), it, onOpenDevice) }
        terminal?.let {
            StatusLight("terminal", vueText("status_terminal"), it.state, onOpenDevice, description = terminalDescription(it))
        }
        scale?.let {
            StatusLight("scale", vueText("status_scale"), it.state, onOpenDevice, description = vueText(it.descriptionKey))
        }
        // "En ligne" on the light, short enough to leave the buttons of the header their room; read out in full.
        if (hubriseVisible) {
            hubrise?.let {
                StatusLight("hubrise", vueText("online_orders"), it, onOpenDevice, spokenName = vueText("online_orders_title"))
            }
        }
    }
}

/** The tooltip of the Vue terminal light, as the accessibility description of this one. */
@Composable
internal fun terminalDescription(light: TerminalLight): String =
    when (light.state) {
        LightState.WARN -> vueText("check_payment_busy")
        LightState.OK -> vueText("check_connected")
        else -> listOfNotNull(vueText("check_unreachable"), light.detail).joinToString(": ")
    }

/**
 * One light: a dot and its label in the figure font, a real button of at least 48 dp (the dot stays small). The FDM
 * label turns red with its light: sales are blocked. The accessibility description is [description] (the reason of a
 * terminal or scale light), else "name : state" like the `aria-label` of the Vue light.
 */
@Composable
private fun StatusLight(
    name: String,
    label: String,
    state: LightState,
    onOpen: (String) -> Unit,
    pulseOnDegrade: Boolean = false,
    description: String? = null,
    spokenName: String = label,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val pulse = pulseOnDegrade && rememberDegradePulse(state)
    val dotScale by animateFloatAsState(
        targetValue = if (pulse) PULSE_SCALE else 1f,
        animationSpec = tween(durationMillis = (PULSE_MS / 2).toInt()),
        label = "lightPulse",
    )
    val spoken = description ?: vueText("status_light_aria", "name" to spokenName, "state" to vueText(stateWordKey(state)))
    // The visible dot and label sit in a box of at least 56 dp; a transparent button lies over it, so the dot and the
    // label stay separate nodes (tests, TalkBack) while the whole box takes the tap.
    Box(modifier = Modifier.heightIn(min = LightHitSize).widthIn(min = LightHitSize)) {
        Row(
            modifier = Modifier.align(Alignment.Center).padding(horizontal = PiliTheme.dimens.spaceXs),
            horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier =
                    Modifier
                        .size(DotSize)
                        .scale(dotScale)
                        .alpha(if (state == LightState.NONE) NONE_ALPHA else 1f)
                        .background(lightColor(c, state), CircleShape)
                        .testTag("status_dot_${name}_${state.name.lowercase()}"),
            )
            Text(
                text = label.uppercase(),
                style = t.body.copy(fontSize = t.sizeSm, fontFamily = t.familyFigures, fontWeight = t.weightBold),
                color = if (pulseOnDegrade && state == LightState.ERR) c.accentDanger else c.textSecondary,
                maxLines = 1,
                overflow = TextOverflow.Clip,
            )
        }
        Box(
            Modifier
                .matchParentSize()
                .testTag("status_light_$name")
                .clickable(role = Role.Button, onClick = { onOpen(name) })
                .semantics { contentDescription = spoken },
        )
    }
}

/** True for [PULSE_MS] after [state] turned amber or red (one pulse, UX guide section 4.2: no continuous loop). */
@Composable
private fun rememberDegradePulse(state: LightState): Boolean {
    var previous by remember { mutableStateOf(state) }
    var pulse by remember { mutableStateOf(false) }
    LaunchedEffect(state) {
        if (state != previous && (state == LightState.WARN || state == LightState.ERR)) {
            pulse = true
            delay(PULSE_MS)
            pulse = false
        }
        previous = state
    }
    return pulse
}

internal fun lightColor(
    colors: PiliColors,
    state: LightState,
): Color =
    when (state) {
        LightState.OK -> colors.accentSuccess
        LightState.WARN -> colors.accentWarning
        LightState.ERR -> colors.accentDanger
        LightState.NONE -> colors.textSecondary
    }
