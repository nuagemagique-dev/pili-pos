package dev.nuagemagique.pilipos.feature.order

import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.format.LineAmount
import dev.nuagemagique.pilipos.ui.format.ProductLabelMode
import dev.nuagemagique.pilipos.ui.state.LineAdd
import uniffi.pos_ffi.AllergenEntry
import uniffi.pos_ffi.CartLine
import uniffi.pos_ffi.Category
import uniffi.pos_ffi.DiscountInput
import uniffi.pos_ffi.MenuItem
import uniffi.pos_ffi.ModifierGroup
import uniffi.pos_ffi.Order
import uniffi.pos_ffi.OrderType
import uniffi.pos_ffi.SheetProductView
import uniffi.pos_ffi.SlipOutcome
import uniffi.pos_ffi.SoldOutItem
import uniffi.pos_ffi.TableInfo
import uniffi.pos_ffi.VatSplitRow

/** The dialog open over the order screen, if any (`pricing` and `choosing` of `OrderView.vue`). */
internal sealed interface OrderDialog {
    /** Nothing is open. */
    data object None : OrderDialog

    /** A free-price product waits for its price; [quantity] comes from the code pad's multiplier. */
    data class Price(
        val item: MenuItem,
        val quantity: Int = 1,
    ) : OrderDialog

    /** A product sold by weight is on the scale; [stage] is where the weighing stands. */
    data class Weighing(
        val item: MenuItem,
        val stage: String = "waiting",
    ) : OrderDialog

    /**
     * A product with option [groups] waits for the picks. [forWeight]: a product sold by weight (a malatang bowl and
     * its broth), weighed with the picks once they are confirmed. [changes]: the cart line whose options are changed
     * ("Modifier"), null to add the product.
     */
    data class Modifiers(
        val item: MenuItem,
        val groups: List<ModifierGroup>,
        val forWeight: Boolean = false,
        val changes: CartLine? = null,
    ) : OrderDialog

    /** The pad of the covers (guests) of the table (UX audit T5): [initial] is what is set now, "" for none. */
    data class Covers(
        val initial: String,
    ) : OrderDialog

    /** "Déplacer": the other tables of the plan, free ones to tap, busy ones dimmed; the order is on table [from]. */
    data class TablePicker(
        val from: Int,
        /** How [from] is written: "A-19" in a zone, "19" without one. */
        val fromLabel: String,
        val tables: List<TableInfo>,
    ) : OrderDialog

    /**
     * "Discount": the dialog of a manager's discount on the order ([lineId] null) or for one line free. [baseCents]
     * is what it applies to: the order's total, or the line's amount.
     */
    data class Discount(
        val lineId: Long?,
        val baseCents: Long,
    ) : OrderDialog

    /**
     * "Note": the kitchen note of line [lineId]; [sent] when the line already went to the kitchen (it prints now).
     * [chips] are the quick notes of this installation (C11), a tap appends one to the note.
     */
    data class Note(
        val lineId: Long,
        val initial: String,
        val sent: Boolean,
        val chips: List<String> = emptyList(),
    ) : OrderDialog

    /** "Payer au retrait": the pad for the pickup time, on [initial] (`HH:MM`) when one is set. */
    data class Pickup(
        val initial: String?,
    ) : OrderDialog

    /** The manager PIN that confirms a discount or its removal; [userName] is shown as the hint. */
    data class DiscountPin(
        val userName: String,
        val action: DiscountAction,
    ) : OrderDialog

    /** The availability of one product ("Épuisé" mode): sold out for the day, until re-enabled, or available. */
    data class SoldOut(
        val item: MenuItem,
    ) : OrderDialog

    /** "Produits épuisés (n)": every product sold out now, each one can be put back on sale. */
    data object SoldOutList : OrderDialog

    /**
     * The allergen sheet of [item] (allergen mode, `AllergenSheetDialog.vue`): [sheet] in the UI language and [sheetFr]
     * in French when that differs, null until read; [error] is the text of a refusal, [printResult] what the last
     * print came to and [busy] a print running.
     */
    data class AllergenSheet(
        val item: MenuItem,
        val sheet: SheetProductView? = null,
        val sheetFr: SheetProductView? = null,
        val error: String? = null,
        val printResult: SlipOutcome? = null,
        val busy: Boolean = false,
    ) : OrderDialog

    /** The amount of a gift voucher to sell (`sellingVoucher` of `OrderView.vue`). */
    data object SellVoucher : OrderDialog

    /**
     * The "Plus" menu of the cart header (`CartMoreMenu.vue`): the cart-level actions this order and role have, read
     * when it opened.
     */
    data class CartMore(
        val canTransfer: Boolean,
        val canDiscount: Boolean,
        val orderDiscounted: Boolean,
        val canCloseUnpaid: Boolean,
        /** The table already got something that can be ordered again. */
        val canRepeat: Boolean = false,
    ) : OrderDialog

    /** "Remettre une tournée": the products the table already got, the drinks picked again as they were. */
    data class Round(
        val rows: List<RoundRow>,
    ) : OrderDialog

    /**
     * "Customer left without paying": a manager confirms with the PIN; [userName] is shown as the hint. While one tap
     * switches staff, [askPin] is false: the manager confirms with a button.
     */
    data class CloseUnpaid(
        val userName: String,
        val askPin: Boolean = true,
    ) : OrderDialog
}

/** What the PIN of a discount confirms. */
internal sealed interface DiscountAction {
    /** Apply [input] to the order or to a line. */
    data class Apply(
        val input: DiscountInput,
    ) : DiscountAction

    /** Remove the order discount ([lineId] null) or the offered line [lineId]. */
    data class Remove(
        val lineId: Long?,
    ) : DiscountAction
}

/** What a cashier picks for a product in the sold-out dialog (`Availability` of `utils/soldOut.ts`). */
internal enum class SoldOutChoice {
    /** Sold out until the end of the business day. */
    DAY,

    /** Sold out until re-enabled. */
    UNTIL,

    /** Available. */
    AVAILABLE,
}

/** The availability a product is in, from the flags the menu read gives (`availabilityOf`). */
internal fun MenuItem.availability(): SoldOutChoice =
    when {
        !soldOut -> SoldOutChoice.AVAILABLE
        soldOutUntil != null -> SoldOutChoice.DAY
        else -> SoldOutChoice.UNTIL
    }

/** One line of the cart column: the engine line and its amount, null until the VAT helper answered. */
internal data class CartRow(
    val line: CartLine,
    val amount: LineAmount?,
    /** A manager may give the line for free ("Offrir"): no change on it and no order discount. */
    val canOffer: Boolean = false,
    /** A manager may remove the line's own change (an offered line). */
    val canRemoveDiscount: Boolean = false,
    /** The line's kitchen note may be written or changed (any staff member, open order). */
    val canNote: Boolean = false,
    /** The options of the line may be changed ([canEditOptions], open order). */
    val canEditOptions: Boolean = false,
)

/**
 * What the cart column shows (`CartSidebar.vue`). The total is the engine's [Order.totalCents] (PD208: nothing is
 * added here); the amounts of the lines and the VAT rows come from `CartAmounts`, the unsent count is
 * `OrderStore.unsentCount` (a quantity, not money).
 */
@Suppress("LongParameterList")
internal data class OrderCartState(
    val order: Order? = null,
    val rows: List<CartRow> = emptyList(),
    val language: AppLanguage = AppLanguage.FR,
    val labelMode: ProductLabelMode = ProductLabelMode.NAME,
    val canPay: Boolean = false,
    /** The VAT included in the total, per rate, as the engine split it. */
    val vatRows: List<VatSplitRow> = emptyList(),
    /** Units ordered and not yet sent to the bar or kitchen. */
    val unsentCount: Int = 0,
    /** "Send to kitchen" is running (`sending`). */
    val sending: Boolean = false,
    /** The provisional bill is being printed (`preBilling`). */
    val preBilling: Boolean = false,
    /** A manager may close the open order unpaid (`canCloseUnpaid`). */
    val canCloseUnpaid: Boolean = false,
    /** A dine-in order with lines may move to another table (`canTransfer`). */
    val canTransfer: Boolean = false,
    /** A manager may give an order discount (`canDiscount`). */
    val canDiscount: Boolean = false,
    /** An order discount applies: the button removes it instead (`orderDiscounted`). */
    val orderDiscounted: Boolean = false,
    /** The last add to the cart: its line flashes for 200 ms. */
    val lastAdd: LineAdd? = null,
    /** How many payment parts taken by hand are kept for this order (UX audit P4): "Parts déjà saisies : N". */
    val heldPartCount: Int = 0,
    /** How the table of the order is written: "A-19" in a zone, "19" without one (UX audit T1). */
    val tableLabel: String? = null,
    /** The covers (guests) set on the table order (UX audit T5); null when none. */
    val covers: Int? = null,
    /** The covers may be set: an open table order. */
    val canSetCovers: Boolean = false,
    /** What a takeaway paid on collection adds to the cart ("À emporter, payer au retrait"). */
    val pickup: PickupView = PickupView(),
    /** The first quick notes, one tap away under the selected line ([LINE_QUICK_NOTES]). */
    val quickNotes: List<String> = emptyList(),
    /** The products those notes are not proposed for ([noKitchenIds]): the drinks. */
    val noKitchen: Set<Long> = emptySet(),
    /** What the last "Remettre une tournée" could not add, one text for each product, until it is tapped away. */
    val roundRefused: List<String> = emptyList(),
    /** An open table already got something that can be ordered again ("Remettre une tournée"). */
    val canRepeat: Boolean = false,
) {
    /** The order goes to the kitchen before it is paid (`kitchenFirst` of `order.ts`): a table, or a takeaway paid on collection. */
    val kitchenFirst: Boolean get() = order?.orderType == OrderType.DINE_IN || pickup.payOnCollection

    /** A takeaway cancelled after the kitchen got it: its empty cart still ends in a sale of 0,00 EUR. */
    val canCloseCancelled: Boolean get() = pickup.payOnCollection && rows.isEmpty() && canPay

    /**
     * The lines the kitchen still has to receive (`sendableLineCount` of `utils/cartPrimary.ts`): unsent quantity
     * and not a bowl's paid option (it follows its bowl). Zero for a takeaway paid at once.
     */
    val sendableLineCount: Int
        get() =
            if (!kitchenFirst) {
                0
            } else {
                rows.count { it.line.unsentQuantity > 0 && it.line.bowlLineId == null }
            }

    /**
     * "Envoyer en cuisine" is the Volt primary (`kitchenIsPrimary`): an order sent before its payment with lines to send, or a role
     * that cannot take payment. PAYER is then an outlined secondary button.
     */
    val kitchenPrimary: Boolean get() = kitchenFirst && (!canPay || sendableLineCount > 0)

    /** The methods are one tap away in the cart; an order with parts already taken goes on in its checkout. */
    val oneTapPay: Boolean get() = canPay && heldPartCount == 0

    /** The "Plus" button of the cart header has at least one action to offer. */
    val hasMoreActions: Boolean get() = canTransfer || canDiscount || canCloseUnpaid || canRepeat
}

/** The "pay on collection" part of a takeaway's cart. */
internal data class PickupView(
    /** The kitchen gets the order before the payment. */
    val payOnCollection: Boolean = false,
    /** When the customer comes (`HH:MM`), if known. */
    val time: String? = null,
    /** "Payer au retrait" shows: an ordinary open takeaway of an installation that has it (off by default). */
    val canSet: Boolean = false,
    /** The cancelled order is being closed. */
    val closing: Boolean = false,
)

/** What the cart column can ask for. */
internal data class OrderCartActions(
    /** PAYER, or "Autre" beside the one-tap methods: the checkout opens to choose. */
    val onPay: () -> Unit = {},
    /** "Carte": the whole total by card, without another tap. */
    val onPayCard: () -> Unit = {},
    /** "Espèces": the checkout opens on the cash given and its change. */
    val onPayCash: () -> Unit = {},
    val onIncrement: (lineId: Long) -> Unit = {},
    val onDecrement: (lineId: Long) -> Unit = {},
    val onRemove: (lineId: Long) -> Unit = {},
    val onSend: () -> Unit = {},
    val onPreBill: () -> Unit = {},
    val onCloseUnpaid: () -> Unit = {},
    val onTransfer: () -> Unit = {},
    val onDiscount: () -> Unit = {},
    val onRemoveOrderDiscount: () -> Unit = {},
    val onOffer: (lineId: Long) -> Unit = {},
    val onRemoveLineDiscount: (lineId: Long) -> Unit = {},
    val onNote: (lineId: Long) -> Unit = {},
    /** A quick note chip of a line: adds it to the note, or takes it off. */
    val onQuickNote: (lineId: Long, chip: String) -> Unit = { _, _ -> },
    /** "Modifier" on a line with options: opens the options dialog on them. */
    val onEditOptions: (lineId: Long) -> Unit = {},
    /** The "Plus" button of the cart header: opens the menu of the rare cart actions. */
    val onMore: () -> Unit = {},
    /** A tap on what the round could not add. */
    val onRoundRefusedSeen: () -> Unit = {},
    /** The covers button of the cart header: opens the pad (UX audit T5). */
    val onCovers: () -> Unit = {},
    /** "Payer au retrait", or its time once it is set: opens the time pad. */
    val onPickup: () -> Unit = {},
    /** Closes a takeaway cancelled after the kitchen got it. */
    val onCloseCancelled: () -> Unit = {},
)

/** The menu part of the screen: the categories, the products of the selected one and what is already in the cart. */
internal data class MenuState(
    val categories: List<Category> = emptyList(),
    val selectedCategoryId: Long? = null,
    val items: List<MenuItem> = emptyList(),
    /** The products of the "Favoris" tab (UX audit C12); the tab shows only while there are some. */
    val favourites: List<MenuItem> = emptyList(),
    /** Units of each product in the cart, for the badges on the product buttons. */
    val cartQuantities: Map<Long, Int> = emptyMap(),
    val language: AppLanguage = AppLanguage.FR,
    val labelMode: ProductLabelMode = ProductLabelMode.NAME,
    /** True once the products of the selected category were read for the engine that is running. */
    val loaded: Boolean = false,
    /** The user may mark products sold out (cashier and manager): the "Épuisé" bar is drawn. */
    val canSoldOut: Boolean = false,
    /** The "Épuisé" mode is on: a tap on a product opens its availability dialog. */
    val soldOutMode: Boolean = false,
    /** The products sold out now (`list_sold_out`), read for cashiers and managers only. */
    val soldOut: List<SoldOutItem> = emptyList(),
    /** Allergen mode: a tap on a product opens its allergen sheet instead of adding it. */
    val allergenMode: Boolean = false,
    /** The 14 allergens in Annex order (`list_allergens`), read when the mode is first turned on. */
    val allergenLegend: List<AllergenEntry> = emptyList(),
    /** Gift vouchers are on: the "Bon cadeau" button shows next to "Allergènes". */
    val giftVouchersEnabled: Boolean = false,
    /** The legend could not be read (`allergens.error` of `OrderView.vue`), already turned into text. */
    val allergenLegendError: String? = null,
    /** The code pad (order entry by menu code): open or not, the typed text, the menu read for the lookups. */
    val codePad: CodePadState = CodePadState(),
)

/** The most covers (guests) a table order takes, as the engine checks (`COVERS_MAX` of `CartSidebar.vue`). */
internal const val COVERS_MAX = 30

/** What the order screen shows. */
internal data class OrderUiState(
    /** False when nobody is logged in: the screen shows an empty state and does not redirect (PD205). */
    val signedIn: Boolean = false,
    val menu: MenuState = MenuState(),
    val cart: OrderCartState = OrderCartState(),
    /** The Z-report reminder banner (`showZWarning`). */
    val zWarning: Boolean = false,
    val dialog: OrderDialog = OrderDialog.None,
) {
    /** The order being taken; null shows the empty state. */
    val order: Order? get() = cart.order
}
