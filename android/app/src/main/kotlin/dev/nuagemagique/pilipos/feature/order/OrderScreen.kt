@file:Suppress("MatchingDeclarationName")

package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.checkout.CheckoutEntryPoint
import dev.nuagemagique.pilipos.feature.checkout.CheckoutRoutes
import dev.nuagemagique.pilipos.feature.tables.TablesRoutes
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.nav.AppNavigator
import dev.nuagemagique.pilipos.ui.components.AmountDialog
import dev.nuagemagique.pilipos.ui.components.ConfirmDialog
import dev.nuagemagique.pilipos.ui.components.NumberKeypad
import dev.nuagemagique.pilipos.ui.components.NumberKeypadSpec
import dev.nuagemagique.pilipos.ui.components.PinDialog
import dev.nuagemagique.pilipos.ui.components.PinMode
import dev.nuagemagique.pilipos.ui.components.PinPadTexts
import dev.nuagemagique.pilipos.ui.components.defaultAmountDialogTexts
import dev.nuagemagique.pilipos.ui.di.rememberEntryPoint
import dev.nuagemagique.pilipos.ui.scaffold.HeaderArea
import dev.nuagemagique.pilipos.ui.scaffold.PosScaffold
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import kotlinx.coroutines.launch
import uniffi.pos_ffi.DiscountInput
import uniffi.pos_ffi.MenuItem
import uniffi.pos_ffi.SoldOutItem

/** What the operator can do on the menu part of the order screen. */
internal data class OrderCallbacks(
    val onCategory: (Long) -> Unit = {},
    val onItem: (MenuItem) -> Unit = {},
    val onPrice: (Long) -> Unit = {},
    val onCancelWeighing: () -> Unit = {},
    val onPicks: (List<Long>) -> Unit = {},
    /** The "Allergènes" button: allergen mode on or off. */
    val onAllergenMode: () -> Unit = {},
    /** Print the open allergen sheet (`false`) or the whole menu's (`true`). */
    val onAllergenPrint: (Boolean) -> Unit = {},
    val onDismiss: () -> Unit = {},
    /** The "Bon cadeau" button: ask for the amount of a voucher to sell. */
    val onSellVoucher: () -> Unit = {},
    /** The amount typed for the voucher. */
    val onVoucherAmount: (Long) -> Unit = {},
    /** The manager PIN of "customer left without paying"; throws what the engine refused. */
    val onUnpaidPin: suspend (String) -> Unit = {},
    /** The confirm button of "customer left without paying" when no PIN is asked: true when the sale was closed. */
    val onUnpaidConfirm: suspend () -> Boolean = { false },
    val describeError: (Throwable) -> String = { it.message.orEmpty() },
    /** The sale was closed unpaid. */
    val onUnpaidDone: () -> Unit = {},
    /** The free table picked in the table picker: the order moves there at once. */
    val onTransferTarget: (Int) -> Unit = {},
    /** The rows of the "Plus" menu: move (change table), discount, remove the discount, customer left. */
    val onMoreTransfer: () -> Unit = {},
    val onMoreDiscount: () -> Unit = {},
    val onMoreDiscountRemove: () -> Unit = {},
    val onMoreUnpaid: () -> Unit = {},
    /** "Remettre une tournée" of the "Plus" menu, then how many of each of its rows. */
    val onMoreRound: () -> Unit = {},
    val onRound: (List<Int>) -> Unit = {},
    /** The covers typed on the pad of the cart header (0 clears them). */
    val onCoversSaved: (Int) -> Unit = {},
    /** The pickup time of a takeaway paid on collection (null for none): the order goes to the kitchen. */
    val onPickupSaved: (String?) -> Unit = {},
    /** The input of the discount dialog. */
    val onDiscountChosen: (DiscountInput) -> Unit = {},
    /** The manager PIN of a discount or its removal; throws what the engine refused. */
    val onDiscountPin: suspend (String) -> Unit = {},
    /** The discount was applied or removed. */
    val onDiscountDone: () -> Unit = {},
    /** The text typed in the note dialog (empty clears the note). */
    val onNoteSaved: (String) -> Unit = {},
    /** The "Épuisé" button: the mode is turned on or off. */
    val onSoldOutMode: () -> Unit = {},
    /** The "Produits épuisés (n)" button. */
    val onSoldOutList: () -> Unit = {},
    /** A choice of the availability dialog, or the re-enable of the list. */
    val onAvailability: (menuItemId: Long, choice: SoldOutChoice) -> Unit = { _, _ -> },
    /** The "Saisie code" button: the code pad is opened or closed. */
    val onCodePadToggle: () -> Unit = {},
    /** The keys of the code pad. */
    val codePad: CodePadActions = CodePadActions(),
)

/**
 * The order route (`OrderView.vue`): builds [MenuViewModel] from the application graph and draws [OrderContent] in
 * the staff scaffold, with the price and options dialogs in the overlay slot (PD214). It does not navigate when it
 * starts and does not redirect (PD205): the order of the route is loaded once the engine is ready and somebody is
 * logged in, and without an order an empty state is shown. It leaves only for the checkout (the pay button) and
 * for the tables (a sale closed unpaid). The root carries the tag `placeholder_order` (PD204: the tag means "feature root").
 */
@Suppress("LongMethod") // Wires every order callback (menu, cart, dialogs, vouchers) to its view model.
@Composable
internal fun OrderRoute(
    navigator: AppNavigator,
    orderId: Long,
) {
    val entry = rememberEntryPoint<OrderEntryPoint>()
    val model = viewModel { MenuViewModel(entry, orderId) }
    val state by model.state.collectAsState()
    // The order of the route and the refusals are the shown screen's job only, not that of one left on the back stack.
    LaunchedEffect(model) {
        launch { model.runClock() }
        model.run()
    }
    val callbacks =
        OrderCallbacks(
            onCategory = model::selectCategory,
            onItem = model::tapItem,
            onPrice = model::confirmPrice,
            onCancelWeighing = model::cancelWeighing,
            onPicks = model::confirmModifiers,
            onAllergenMode = model::toggleAllergenMode,
            onAllergenPrint = model::printAllergenSheet,
            onDismiss = model::dismissDialog,
            onSoldOutMode = model::toggleSoldOutMode,
            onSoldOutList = model::openSoldOutList,
            onAvailability = model::setAvailability,
            onCodePadToggle = model.codePad::toggle,
            codePad =
                CodePadActions(
                    onKey = model.codePad::type,
                    onBackspace = model.codePad::backspace,
                    onClear = model.codePad::clear,
                    onSubmit = model.codePad::submit,
                    onNameMode = model.codePad::toggleName,
                ),
            onSellVoucher = model::askGiftVoucher,
            onVoucherAmount = model::confirmGiftVoucher,
            onUnpaidPin = model::closeUnpaid,
            onUnpaidConfirm = model::confirmUnpaid,
            describeError = model::describe,
            onMoreTransfer = model::askTransfer,
            onMoreDiscount = { model.askDiscount() },
            onMoreDiscountRemove = { model.askRemoveDiscount() },
            onMoreUnpaid = model::askCloseUnpaid,
            onMoreRound = model::askRound,
            onRound = model::confirmRound,
            onTransferTarget = model::confirmTransfer,
            onDiscountChosen = model::chooseDiscount,
            onDiscountPin = model::confirmDiscountPin,
            onDiscountDone = model::discountDone,
            onNoteSaved = model::saveNote,
            onCoversSaved = model::saveCovers,
            onPickupSaved = model::savePickup,
            onUnpaidDone = {
                model.unpaidClosed()
                navigator.navigate(TablesRoutes.TABLES)
            },
        )
    val sales = rememberEntryPoint<CheckoutEntryPoint>().sales()
    val openCheckout: () -> Unit = {
        sales.disarm()
        state.order?.let { navigator.navigate(CheckoutRoutes.checkout(it.id)) }
    }
    val cartActions =
        OrderCartActions(
            onPay = openCheckout,
            onPayCash = openCheckout,
            onPayCard = {
                state.order?.let {
                    if (sales.armCard(it.id, it.totalCents)) navigator.navigate(CheckoutRoutes.checkout(it.id))
                }
            },
            onIncrement = model::incrementLine,
            onDecrement = model::decrementLine,
            onRemove = model::removeLine,
            onSend = { model.sendToKitchen { navigator.navigate(TablesRoutes.TABLES) } },
            onPreBill = model::printPreBill,
            onCloseUnpaid = model::askCloseUnpaid,
            onTransfer = model::askTransfer,
            onMore = model::openCartMore,
            onRoundRefusedSeen = model::dismissRoundRefused,
            onCovers = model::askCovers,
            onPickup = model::askPickup,
            onCloseCancelled = { model.closeCancelledPickup { navigator.navigate(TablesRoutes.TABLES) } },
            onDiscount = { model.askDiscount() },
            onRemoveOrderDiscount = { model.askRemoveDiscount() },
            onOffer = { model.askDiscount(it) },
            onRemoveLineDiscount = { model.askRemoveDiscount(it) },
            onNote = model::askNote,
            onQuickNote = model::toggleQuickNote,
            onEditOptions = model::askOptions,
        )
    PosScaffold(
        area = HeaderArea.ORDER,
        navigator = navigator,
        modifier = Modifier.testTag("placeholder_order"),
        overlay = { OrderDialogs(state.dialog, callbacks, state.menu.soldOut, state.menu.language) },
    ) {
        OrderContent(state, callbacks, cartActions)
    }
}

/**
 * The order screen, stateless: the Z reminder, then the code pad when it is open, the category tabs, the toolbar row and
 * the product grid, and the cart column on the right, laid out for 1920 x 1080 dp. Without a user or without
 * an order it shows an empty state instead. Test tags: `order_z_warning`, `order_empty` and those of [CategoryTabs],
 * [ModeToolbar], [MenuGrid], [CodePad] and [OrderCartColumn].
 */
@Composable
internal fun OrderContent(
    state: OrderUiState,
    callbacks: OrderCallbacks,
    cartActions: OrderCartActions,
    modifier: Modifier = Modifier,
) {
    val c = PiliTheme.colors
    if (!state.signedIn || state.order == null) {
        Box(modifier.fillMaxSize().background(c.bgPrimary).testTag("order_empty"), contentAlignment = Alignment.Center) {
            Text(uiText(R.string.ui_order_empty), style = PiliTheme.typography.title, color = c.textSecondary)
        }
        return
    }
    val menu = state.menu
    val color = menu.categories.firstOrNull { it.id == menu.selectedCategoryId }?.color
    val tileColors = favouriteTileColors(menu)
    Column(modifier.fillMaxSize().background(c.bgPrimary)) {
        if (state.zWarning) ZReportWarning()
        Row(Modifier.weight(1f).fillMaxWidth()) {
            // On the left edge over the whole height, so letters, digits and OK all fit (owner request 2026-12-22).
            if (menu.codePad.open) CodePad(menu.codePad, callbacks.codePad)
            Column(Modifier.weight(1f).fillMaxHeight()) {
                CategoryTabs(
                    menu.categories,
                    menu.selectedCategoryId,
                    menu.language,
                    callbacks.onCategory,
                    showFavourites = menu.favourites.isNotEmpty(),
                    narrow = menu.codePad.open,
                )
                ModeToolbar(
                    menu,
                    ModeToolbarActions(
                        onSoldOutMode = callbacks.onSoldOutMode,
                        onSoldOutList = callbacks.onSoldOutList,
                        onCodePad = callbacks.onCodePadToggle,
                        onAllergenMode = callbacks.onAllergenMode,
                        onSellVoucher = callbacks.onSellVoucher,
                    ),
                )
                // A code that finds nothing is said once, under the field near the finger; the grid keeps the
                // category instead of an empty "no dish" page (UX review 2026-12-18 section 3.1).
                val results = menu.codePad.results?.takeIf { it.isNotEmpty() }
                MenuGrid(
                    items = results ?: menu.items,
                    categoryColor = if (results != null) null else parseCategoryColor(color),
                    cartQuantities = menu.cartQuantities,
                    language = menu.language,
                    labelMode = menu.labelMode,
                    loaded = menu.loaded,
                    onAdd = callbacks.onItem,
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                    highlightId = menu.codePad.pick?.id,
                    categoryColors = if (results == null) tileColors else null,
                    columns = if (menu.codePad.open) GRID_COLUMNS_WITH_PAD else GRID_COLUMNS,
                )
            }
            OrderCartColumn(state.cart, cartActions, Modifier.width(PiliTheme.dimens.cartWidth).fillMaxHeight())
        }
    }
}

/** The banner that says the previous day's Z is missing. Test tag: `order_z_warning`. */
@Composable
private fun ZReportWarning() {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    Text(
        text = vueText("z_report_warning"),
        style = t.body.copy(fontSize = t.sizeLg, fontWeight = t.weightBold),
        color = c.textOnAccent,
        modifier =
            Modifier
                .fillMaxWidth()
                .background(c.accentWarning)
                .padding(horizontal = 20.dp, vertical = 14.dp)
                .testTag("order_z_warning"),
    )
}

/** The "Favoris" tab mixes products of every category: each tile keeps the colour of its own category (else null). */
@Composable
private fun favouriteTileColors(menu: MenuState): Map<Long, Color?>? =
    remember(menu.categories, menu.selectedCategoryId == FAVOURITES_TAB) {
        if (menu.selectedCategoryId == FAVOURITES_TAB) menu.categories.associate { it.id to parseCategoryColor(it.color) } else null
    }

/**
 * The open dialog, over everything: the price of a free-price product, the options of a product, the availability of a
 * product or the list of the sold-out ones (`OrderView.vue`), or the free table to move the order to or the manager PIN
 * of an unpaid close (`CartSidebar.vue`).
 */
@Suppress("CyclomaticComplexMethod") // One branch per dialog of the order screen, nothing else.
@Composable
internal fun BoxScope.OrderDialogs(
    dialog: OrderDialog,
    callbacks: OrderCallbacks,
    soldOut: List<SoldOutItem> = emptyList(),
    language: AppLanguage = AppLanguage.FR,
) {
    when (dialog) {
        OrderDialog.None -> Unit
        is OrderDialog.Price ->
            AmountDialog(
                title = vueText("open_price_title"),
                itemName = dialog.item.name,
                texts = defaultAmountDialogTexts(),
                onConfirm = callbacks.onPrice,
                onCancel = callbacks.onDismiss,
            )
        is OrderDialog.Weighing -> WeighDialog(dialog, callbacks.onCancelWeighing)
        OrderDialog.SellVoucher ->
            AmountDialog(
                title = vueText("gv_sell_title"),
                itemName = vueText("gv_sell_item"),
                texts = defaultAmountDialogTexts(),
                onConfirm = callbacks.onVoucherAmount,
                onCancel = callbacks.onDismiss,
            )
        is OrderDialog.Modifiers ->
            ModifierDialog(
                dialog.item,
                dialog.groups,
                onConfirm = callbacks.onPicks,
                onCancel = callbacks.onDismiss,
                forWeight = dialog.forWeight,
                changes = dialog.changes,
            )
        is OrderDialog.CartMore -> CartMoreDialog(dialog, callbacks)
        is OrderDialog.Round -> RoundDialog(dialog.rows, language, onConfirm = callbacks.onRound, onCancel = callbacks.onDismiss)
        is OrderDialog.Covers -> CoversDialog(dialog, callbacks)
        is OrderDialog.Pickup -> PickupDialog(dialog.initial, onConfirm = callbacks.onPickupSaved, onCancel = callbacks.onDismiss)
        is OrderDialog.TablePicker ->
            TablePickerDialog(dialog.fromLabel, dialog.tables, onPick = callbacks.onTransferTarget, onCancel = callbacks.onDismiss)
        is OrderDialog.SoldOut -> SoldOutDialog(dialog.item, callbacks.onAvailability, callbacks.onDismiss)
        OrderDialog.SoldOutList -> SoldOutList(soldOut, callbacks.onAvailability, callbacks.onDismiss)
        is OrderDialog.CloseUnpaid ->
            if (dialog.askPin) CloseUnpaidDialog(dialog.userName, callbacks) else ConfirmUnpaidDialog(callbacks)
        is OrderDialog.Discount ->
            DiscountDialog(dialog.baseCents, dialog.lineId, onConfirm = callbacks.onDiscountChosen, onCancel = callbacks.onDismiss)
        is OrderDialog.DiscountPin -> DiscountPinDialog(dialog, callbacks)
        is OrderDialog.Note ->
            NoteDialog(dialog.initial, dialog.sent, dialog.chips, onConfirm = callbacks.onNoteSaved, onCancel = callbacks.onDismiss)
        is OrderDialog.AllergenSheet ->
            AllergenSheetDialog(dialog, language, onPrint = callbacks.onAllergenPrint, onClose = callbacks.onDismiss)
    }
}

/** The covers of the table: 1 to [COVERS_MAX], an empty entry clears them. */
@Composable
private fun CoversDialog(
    dialog: OrderDialog.Covers,
    callbacks: OrderCallbacks,
) {
    NumberKeypad(
        spec =
            NumberKeypadSpec(
                tag = "covers",
                title = vueText("covers_title"),
                initial = dialog.initial,
                maxDigits = 2,
                min = 0L,
                max = COVERS_MAX.toLong(),
            ),
        onConfirm = { callbacks.onCoversSaved(it.toIntOrNull() ?: 0) },
        onCancel = callbacks.onDismiss,
    )
}

/** The manager PIN of a discount or of its removal (`PinDialog.vue` with `discount_hint` or `discount_remove_hint`). */
@Composable
private fun DiscountPinDialog(
    dialog: OrderDialog.DiscountPin,
    callbacks: OrderCallbacks,
) {
    val hint = vueText(if (dialog.action is DiscountAction.Remove) "discount_remove_hint" else "discount_hint")
    PinDialog(
        mode = PinMode.Verify,
        texts = pinTexts(if (dialog.userName.isBlank()) hint else dialog.userName + "\n" + hint),
        onSubmit = callbacks.onDiscountPin,
        describeError = callbacks.describeError,
        onDone = callbacks.onDiscountDone,
        onCancel = callbacks.onDismiss,
    )
}

/** "Customer left without paying" while one tap switches staff: a red confirm button instead of the PIN. */
@Composable
private fun ConfirmUnpaidDialog(callbacks: OrderCallbacks) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    ConfirmDialog(
        title = vueText("unpaid_close"),
        message = uiText(R.string.ui_staff_unpaid_message),
        confirmText = uiText(R.string.ui_staff_unpaid_action),
        cancelText = vueText("back"),
        onConfirm = {
            if (!busy) {
                busy = true
                scope.launch {
                    val closed = callbacks.onUnpaidConfirm()
                    busy = false
                    if (closed) callbacks.onUnpaidDone()
                }
            }
        },
        onCancel = { if (!busy) callbacks.onDismiss() },
        modifier = Modifier.testTag("unpaid_confirm_dialog"),
        destructive = true,
    )
}

/** The manager PIN of "customer left without paying" (`PinDialog.vue` with the hint `unpaid_hint`). */
@Composable
private fun CloseUnpaidDialog(
    userName: String,
    callbacks: OrderCallbacks,
) {
    val hint = vueText("unpaid_hint")
    val texts = pinTexts(if (userName.isBlank()) hint else userName + "\n" + hint)
    PinDialog(
        mode = PinMode.Verify,
        texts = texts,
        onSubmit = callbacks.onUnpaidPin,
        describeError = callbacks.describeError,
        onDone = callbacks.onUnpaidDone,
        onCancel = callbacks.onDismiss,
    )
}

/** The captions of the manager PIN pad, with [hint] under the title. */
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
