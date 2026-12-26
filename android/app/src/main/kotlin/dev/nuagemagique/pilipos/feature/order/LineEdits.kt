package dev.nuagemagique.pilipos.feature.order

import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.GIFT_VOUCHER_DEPARTMENT
import dev.nuagemagique.pilipos.ui.feedback.ToastAction
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import dev.nuagemagique.pilipos.ui.format.ProductLabelMode
import dev.nuagemagique.pilipos.ui.format.bilingualName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import uniffi.pos_ffi.AddOrderLineInput
import uniffi.pos_ffi.AddWithModifiersInput
import uniffi.pos_ffi.CartLine
import uniffi.pos_ffi.MenuItem
import uniffi.pos_ffi.OrderLine

/** How long the "Annuler" of a removed line stays on screen, in milliseconds (as for a table move). */
internal const val REMOVE_UNDO_TTL_MS: Long = 5_000L

/**
 * The options recorded on a till line ([CartLine.modifiersJson]), each id as often as it was picked; empty for a line
 * without options and for the notes of an online order (texts, not options).
 */
internal fun lineOptionIds(raw: String?): List<Long> =
    lineOptions(raw).flatMap { option -> List(option.optInt("quantity", 1)) { option.getLong("id") } }

/** The names of the options recorded on a till line, "2 × Miso" for one picked twice. */
internal fun lineOptionNames(raw: String?): List<String> =
    lineOptions(raw).map { option ->
        val count = option.optInt("quantity", 1)
        if (count > 1) "$count × ${option.optString("name")}" else option.optString("name")
    }

private fun lineOptions(raw: String?): List<JSONObject> =
    try {
        val options = JSONArray(raw.orEmpty().ifBlank { "[]" })
        (0 until options.length()).mapNotNull { options.opt(it) as? JSONObject }.filter { it.has("id") }
    } catch (_: JSONException) {
        emptyList()
    }

/** Nothing on the line is the scale's, a voucher's, the platform's or a manager's: the till can order it again as it was. */
private fun CartLine.isPlain(): Boolean =
    weightGrams == null && bowlLineId == null && departmentId != GIFT_VOUCHER_DEPARTMENT && !online && priceChanges.isEmpty()

/** "Modifier" is offered on a line with options that the till may change (`do_change_line_modifiers`). */
internal fun canEditOptions(line: CartLine): Boolean = line.isPlain() && lineOptionIds(line.modifiersJson).isNotEmpty()

/**
 * What the operator corrects on a cart line in one tap (UX study 2026-12-22): "Annuler" for 5 s after "Supprimer", and
 * "Modifier" on a line with options. Both are ordinary order entries: a removal undone is the product ordered again
 * (the removal and the new entry both stay in the journal), and changed options are a correction and a new entry.
 */
internal class LineEdits(
    private val entry: OrderEntryPoint,
    private val scope: CoroutineScope,
    /** The order [CartLine.orderId] is the one on this screen. */
    private val isCurrent: (orderId: Long) -> Boolean,
    private val showDialog: (OrderDialog) -> Unit,
) {
    private val order = entry.order()
    private val undoToasts = mutableListOf<Long>()

    /** "Supprimer": the line goes at once; "Annuler" shows when it can be ordered again as it was. */
    fun remove(lineId: Long) {
        val line = order.lines.value.firstOrNull { it.id == lineId }
        scope.launch {
            if (order.removeLine(lineId) && line != null && line.isPlain()) offerUndo(line)
        }
    }

    /** The screen is left (another table, the checkout): what was removed is not put back from there. */
    fun forget() {
        undoToasts.forEach(entry.toasts()::dismiss)
        undoToasts.clear()
    }

    private fun offerUndo(line: CartLine) {
        val language = entry.settings().language.value
        val sent = line.quantity - line.unsentQuantity.coerceAtLeast(0L) > 0 && order.current.value?.tableNumber != null
        val text = if (sent) R.string.ui_order_line_removed_sent else R.string.ui_order_line_removed
        val name = "${line.quantity} × ${bilingualName(line, language, ProductLabelMode.NAME).primary}"
        undoToasts +=
            entry.toasts().showWithAction(
                entry.catalog().text(text, language, mapOf("name" to name)),
                ToastAction(entry.catalog().text("transfer_undo", language)) { orderAgain(line) },
                REMOVE_UNDO_TTL_MS,
            )
    }

    /** A new line like [line]: same product, quantity, options and note, a free price as it was typed. */
    private suspend fun orderAgain(line: CartLine) {
        if (!isCurrent(line.orderId)) return
        val item = product(line) ?: return
        addLike(item, line, line.quantity, line.kitchenNote)
    }

    /** Orders [quantity] of [item] with the options and the typed price of [line]; false when the engine refused. */
    private suspend fun addLike(
        item: MenuItem,
        line: CartLine,
        quantity: Int,
        note: String?,
    ): Boolean {
        val options = lineOptionIds(line.modifiersJson)
        return order.addLineWith(item, quantity) { orderId ->
            entry.gateway().call { engine ->
                val added: OrderLine =
                    if (options.isEmpty()) {
                        val price = line.unitPriceCents.takeIf { item.openPrice }
                        engine.addOrderLine(AddOrderLineInput(orderId, item.id, quantity, null, price))
                    } else {
                        engine.addOrderLineWithModifiers(AddWithModifiersInput(orderId, item.id, quantity, options))
                    }
                note?.takeIf { it.isNotBlank() }?.let { engine.setLineNote(added.id, it) }
                added
            }
        }
    }

    /** "Remettre une tournée": what the table already got and the menu still sells, to pick from. */
    fun askRound() {
        scope.launch {
            val language = entry.settings().language.value
            attempt { entry.gateway().call { engine -> engine.getMenuItems(null, language.code) } }.fold(
                onSuccess = { menu ->
                    val rows = roundRows(order.lines.value, menu)
                    if (rows.isEmpty()) {
                        entry.toasts().show(entry.catalog().text(R.string.ui_order_round_none, language), ToastVariant.Warning)
                    } else if (order.current.value?.id?.let(isCurrent) == true) {
                        showDialog(OrderDialog.Round(rows))
                    }
                },
                onFailure = { entry.errors().show(it, language) },
            )
        }
    }

    /**
     * The round picked ([picked]: how many of each row): each one is a new line like the first time, without its note,
     * and waits for "Envoyer en cuisine" as any other. A refused product is said and the others still go in.
     */
    fun addRound(
        rows: List<RoundRow>,
        picked: List<Int>,
    ) {
        scope.launch {
            rows.zip(picked).filter { it.second > 0 }.forEach { (row, quantity) ->
                if (isCurrent(row.line.orderId)) addLike(row.item, row.line, quantity, note = null)
            }
        }
    }

    /** "Modifier": the options dialog opens on what the line has. */
    fun askOptions(lineId: Long) {
        val line = order.lines.value.firstOrNull { it.id == lineId }
        if (line == null || !isCurrent(line.orderId) || !canEditOptions(line)) return
        scope.launch {
            val item = product(line) ?: return@launch
            val language = entry.settings().language.value
            attempt { entry.gateway().call { engine -> engine.getItemModifiers(item.id, language.code) } }.fold(
                onSuccess = { groups -> showDialog(OrderDialog.Modifiers(item, groups, changes = line)) },
                onFailure = { entry.errors().show(it, language) },
            )
        }
    }

    /** The options picked for [line]: the engine corrects it and orders the product again, in one step. */
    fun changeOptions(
        item: MenuItem,
        line: CartLine,
        options: List<Long>,
    ) {
        scope.launch {
            order.addLineWith(item, line.quantity) { entry.gateway().call { engine -> engine.changeLineModifiers(line.id, options) } }
        }
    }

    /** The product of [line] in the menu; a toast says so when it is not on sale any more. */
    private suspend fun product(line: CartLine): MenuItem? {
        val language = entry.settings().language.value
        val items = attempt { entry.gateway().call { engine -> engine.getMenuItems(null, language.code) } }
        val item = items.getOrNull()?.firstOrNull { it.id == line.menuItemId }
        val error = items.exceptionOrNull()
        when {
            error != null -> entry.errors().show(error, language)
            item == null ->
                entry.toasts().show(
                    entry.catalog().text("err_product_unavailable", language, mapOf("product" to line.name)),
                    ToastVariant.Error,
                )
        }
        return item
    }
}
