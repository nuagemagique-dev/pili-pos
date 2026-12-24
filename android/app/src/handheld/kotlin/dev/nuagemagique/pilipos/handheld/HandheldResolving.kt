package dev.nuagemagique.pilipos.handheld

import androidx.activity.compose.BackHandler
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.settings.ActionButton
import dev.nuagemagique.pilipos.feature.settings.PanelText
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.PiliDialog
import dev.nuagemagique.pilipos.ui.components.PinDialog
import dev.nuagemagique.pilipos.ui.components.PinMode
import dev.nuagemagique.pilipos.ui.components.PinPadTexts
import dev.nuagemagique.pilipos.ui.components.TextKeyboardDialog
import dev.nuagemagique.pilipos.ui.components.TextKeyboardSpec
import dev.nuagemagique.pilipos.ui.format.formatEuro
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.HandheldPayment
import uniffi.pos_ffi.ManualCardKind
import uniffi.pos_ffi.ManualEftOutcome
import java.time.Instant

/** The longest reference the manager can type. */
private const val REFERENCE_MAX = 64

/** Kept with the resolution in the engine's journal: what the manager was asked to do. */
internal const val RESOLUTION_REASON = "Journal de l'app de paiement lu par le gérant"

/** The cards a manager finds in the journal. The journal seldom tells debit from credit, so only the sure ones do. */
internal enum class HandheldCard(
    val brand: String?,
    val kind: ManualCardKind,
) {
    BANCONTACT("Bancontact", ManualCardKind.DEBIT),
    MAESTRO("Maestro", ManualCardKind.DEBIT),
    VISA("Visa", ManualCardKind.UNKNOWN),
    MASTERCARD("Mastercard", ManualCardKind.UNKNOWN),
    OTHER(null, ManualCardKind.UNKNOWN),
}

/** What the manager found out about a payment: the sentence above the PIN, and the one after it. */
internal sealed class HandheldOutcome(
    @StringRes val question: Int,
    @StringRes val done: Int,
) {
    /** The journal has no charge. */
    data object NotCharged : HandheldOutcome(R.string.hht_resolve_pin_not_charged, R.string.hht_resolve_done_not_charged)

    /** The journal has the charge, under [reference]. */
    data class Charged(
        val reference: String,
        val card: HandheldCard,
    ) : HandheldOutcome(R.string.hht_resolve_pin_charged, R.string.hht_resolve_done_charged)

    /** The charge of a conflict was given back. */
    data object Refunded : HandheldOutcome(R.string.hht_resolve_pin_refunded, R.string.hht_resolve_done_refunded)

    /** For the engine; null when there is nothing to settle. */
    fun manual(): ManualEftOutcome? =
        when (this) {
            NotCharged -> ManualEftOutcome.Declined
            is Charged -> ManualEftOutcome.Approved(reference, card.kind, card.brand)
            Refunded -> null
        }
}

/** Where the manager is in settling [payment]. */
internal sealed interface HandheldResolving {
    val payment: HandheldPayment

    /** Was the card charged? */
    data class Asking(
        override val payment: HandheldPayment,
    ) : HandheldResolving

    /** It was: under which reference? */
    data class Reference(
        override val payment: HandheldPayment,
    ) : HandheldResolving

    /** With which card? */
    data class Card(
        override val payment: HandheldPayment,
        val reference: String,
    ) : HandheldResolving

    /** The manager confirms [outcome] with the PIN. */
    data class Pin(
        override val payment: HandheldPayment,
        val outcome: HandheldOutcome,
    ) : HandheldResolving
}

/** The dialogs that settle a payment. */
@Composable
internal fun ResolvingDialogs(
    step: HandheldResolving,
    now: Instant,
    callbacks: HandheldCallbacks,
) {
    val cancel = { callbacks.onResolving(null) }
    BackHandler(onBack = cancel)
    when (step) {
        is HandheldResolving.Asking -> AskingDialog(step.payment, now, callbacks.onResolving)
        is HandheldResolving.Reference ->
            TextKeyboardDialog(
                spec =
                    TextKeyboardSpec(
                        tag = "handheld_reference",
                        title = uiText(R.string.hht_resolve_reference),
                        placeholder = uiText(R.string.hht_resolve_reference_hint),
                        initial = step.payment.providerReference.orEmpty(),
                        maxLength = REFERENCE_MAX,
                        caseToggle = true,
                    ),
                onConfirm = { text ->
                    // The engine refuses a charge without its reference: the keyboard stays.
                    if (text.isNotBlank()) callbacks.onResolving(HandheldResolving.Card(step.payment, text.trim()))
                },
                onCancel = cancel,
            )
        is HandheldResolving.Card -> CardDialog(step, callbacks.onResolving)
        is HandheldResolving.Pin ->
            PinDialog(
                mode = PinMode.Verify,
                texts = pinTexts(hhtText(step.outcome.question, step.payment.tableLabel, formatEuro(step.payment.amountCents))),
                onSubmit = callbacks.onPin,
                describeError = callbacks.describeRefusal,
                onDone = callbacks.onResolved,
                onCancel = cancel,
                modifier = Modifier.testTag("handheld_pin"),
            )
    }
}

/** Test tags: `handheld_asking`, `handheld_charged`, `handheld_not_charged`, `handheld_resolve_cancel`. */
@Composable
private fun AskingDialog(
    payment: HandheldPayment,
    now: Instant,
    onResolving: (HandheldResolving?) -> Unit,
) {
    PiliDialog(
        title = uiText(R.string.hht_resolve_title),
        onDismissRequest = null,
        modifier = Modifier.testTag("handheld_asking"),
        actions = { CancelButton { onResolving(null) } },
    ) {
        PanelText(uiText(R.string.hht_resolve_text), color = PiliTheme.colors.textPrimary)
        PanelText(
            hhtText(R.string.hht_resolve_find, formatEuro(payment.amountCents), paymentTime(payment, now), payment.reference),
            color = PiliTheme.colors.textPrimary,
        )
        PanelText(uiText(R.string.hht_resolve_other_amount))
        ActionButton(
            uiText(R.string.hht_resolve_charged),
            { onResolving(HandheldResolving.Reference(payment)) },
            Modifier.fillMaxWidth().testTag("handheld_charged"),
        )
        ActionButton(
            uiText(R.string.hht_resolve_not_charged),
            { onResolving(HandheldResolving.Pin(payment, HandheldOutcome.NotCharged)) },
            Modifier.fillMaxWidth().testTag("handheld_not_charged"),
        )
    }
}

/** Test tags: `handheld_card`, `handheld_card_<name>`. */
@Composable
private fun CardDialog(
    step: HandheldResolving.Card,
    onResolving: (HandheldResolving?) -> Unit,
) {
    PiliDialog(
        title = uiText(R.string.hht_resolve_brand),
        onDismissRequest = null,
        modifier = Modifier.testTag("handheld_card"),
        actions = { CancelButton { onResolving(null) } },
    ) {
        HandheldCard.entries.forEach { card ->
            ActionButton(
                card.brand ?: uiText(R.string.hht_resolve_brand_other),
                { onResolving(HandheldResolving.Pin(step.payment, HandheldOutcome.Charged(step.reference, card))) },
                Modifier.fillMaxWidth().testTag("handheld_card_${card.name.lowercase()}"),
            )
        }
    }
}

@Composable
private fun CancelButton(onClick: () -> Unit) =
    PiliButton(
        uiText(R.string.hht_pair_cancel),
        onClick,
        Modifier.testTag("handheld_resolve_cancel"),
        variant = PiliButtonVariant.Secondary,
    )

@Composable
private fun pinTexts(hint: String): PinPadTexts =
    PinPadTexts(
        title = vueText("pin_enter"),
        hint = hint,
        enterPrompt = vueText("pin_enter"),
        confirmPrompt = vueText("pin_confirm"),
        mismatch = vueText("pin_mismatch"),
        cancel = vueText("back"),
        clearLabel = uiText(R.string.ui_common_numpad_clear),
        backspaceLabel = uiText(R.string.ui_common_numpad_backspace),
    )
