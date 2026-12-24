@file:Suppress("MatchingDeclarationName")

package dev.nuagemagique.pilipos.waiter.i18n

import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.ErrorView
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro
import timber.log.Timber

/** A code of `pos-lan-types` or `pos-handheld` the app itself reacts to. */
internal object Codes {
    const val INTERNAL = "internal"
    const val OFFLINE = "offline"
    const val PROTOCOL_UNSUPPORTED = "protocol_unsupported"
    const val SESSION_EXPIRED = "session_expired"
    const val STORAGE = "storage"
    const val PIN_LOCKED = "pin_locked"
    const val AMOUNT_CHANGED = "amount_changed"
    const val TABLE_IN_USE = "table_in_use_on_till"
    const val PRODUCT_UNAVAILABLE = "product_unavailable"
    const val PRODUCT_SOLD_OUT = "product_sold_out"
    const val PAYMENT_DISABLED = "payment_disabled"
    const val PAYMENT_CONFLICT = "payment_conflict"
    const val PAYMENT_APP_MISSING = "payment_app_missing"
    const val DRAFT_LOCKED = "draft_locked"
    const val PRINT_UNAVAILABLE = "print_unavailable"
    const val PRINT_ALREADY_DONE = "print_already_done"
}

/** The parameters of a text in the order of its placeholders (UX section 10). */
private val ParameterNames: Map<String, List<String>> =
    mapOf(
        Codes.PIN_LOCKED to listOf("seconds"),
        Codes.TABLE_IN_USE to listOf("table"),
        Codes.AMOUNT_CHANGED to listOf("amount"),
        Codes.PRODUCT_UNAVAILABLE to listOf("product"),
        "modifier_count" to listOf("group", "min", "max"),
    )

/** An error of a [code] without parameters. */
fun errorOf(code: String): ErrorView = ErrorView(code, emptyMap())

/** The same error with [name] set to [value]: a label or a product name in place of a number. */
fun ErrorView.with(
    name: String,
    value: String,
): ErrorView = copy(params = params + (name to value))

/** The text of [error]. An unknown code or a missing parameter gives the text of `internal`; the log has the rest. */
fun errorText(error: ErrorView): UiText {
    val names = ParameterNames[error.code].orEmpty()
    val values =
        names.mapNotNull { name ->
            val value = error.params[name]
            if (name == "amount") value?.toLongOrNull()?.let(::formatEuro) else value
        }
    val id = ErrorTextIds[error.code]
    if (id == null || values.size < names.size) {
        Timber.w("no text for error %s", error.code)
        return UiText(R.string.hh_err_internal)
    }
    return UiText(id, values)
}
