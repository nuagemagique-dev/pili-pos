# Parity: online orders (webshop)

Port of `ui/src/views/WebshopOrdersView.vue` (card P5b-T11) on the shared state of card P5b-T5
(`ui/state/WebshopOrdersStore.kt`). The screen is a native Compose view of module `:app`, package
`dev.nuagemagique.pilipos.feature.webshop`, laid out for 1920 x 1080 dp. The engine owns every rule (what is signed,
the VAT, the refund, the printed tickets); the screen only reads the records it lists and calls the commands through
the store.

## Rows

| Vue | Compose | Commands |
| --- | --- | --- |
| ui/src/views/WebshopOrdersView.vue, components/WebshopRejectDialog.vue, utils/webshopRights.ts (board, cards, actions, reject reasons, rights, delays, prints, resync) | feature/webshop/WebshopScreen.kt (WebshopRoute, WebshopContent), WebshopCard.kt, WebshopItems.kt, WebshopChannel.kt, WebshopButton.kt, WebshopDialogs.kt, WebshopCancelDialogs.kt, WebshopViewModel.kt, WebshopRules.kt, WebshopEntryPoint.kt; OnlineAlert.kt and OnlineAlertModel.kt (Android only) | `pull_online_orders` |
| stores/webshopOrders.ts (list, refetch on events) | ui/state/WebshopOrdersStore.kt (fetchOrders) | `hubrise_list_webshop_orders` |
| stores/webshopOrders.ts (acceptOrder, rejectOrder) | ui/state/WebshopOrdersStore.kt (acceptOrder, rejectOrder) | `webshop_accept_order` `webshop_reject_order` |
| stores/webshopOrders.ts (startPreparation, markReady, markOutForDelivery, delayByMinutes) | ui/state/WebshopOrdersStore.kt (patchStatus, delayByMinutes) | `hubrise_patch_order_status` `hubrise_set_confirmed_time` |
| stores/webshopOrders.ts (completeOrder, refundOrder, closeCancelledOrder) | ui/state/WebshopOrdersStore.kt (completeOrder, refundOrder, closeCancelledOrder; `collectOrder` and `collectOnTerminal` stay as tested API but the board no longer calls them, see the next row) | `webshop_complete_order` `webshop_refund_order` `webshop_close_cancelled_order` |
| WebshopOrdersView.vue (`collectAtCheckout`: "Encaisser espèces" and "Encaisser carte", on Android "Espèces" and "Carte", of an unpaid order open the checkout for that order, UX audit O2), stores/order.ts (`beginOnlineCollect`, `onlineCollect`) | feature/webshop/WebshopViewModel.kt (`WebshopEffect.OpenCheckout`, `primary`, `collectCard`), WebshopScreen.kt (navigates to `CheckoutRoutes.checkoutOnline`), feature/checkout/CheckoutViewModel.kt (`ensureOrder` -> `OrderStore.beginOnlineCollect`, the handover with the payment parts), ui/state/OrderStore.kt (`beginOnlineCollect`, `onlineCollect`; the online order never becomes the engine's active order) | `webshop_handover_order` |
| stores/webshopOrders.ts (printKitchen, printCustomer) | ui/state/WebshopOrdersStore.kt (printKitchen, printCustomer) | `print_webshop_kitchen` `print_webshop_customer` |
| components/OnlineOrdersNavButton.vue | ui/scaffold/AppHeader.kt (online orders button, PendingBadge) over ui/state/WebshopOrdersStore.kt (pendingCount) | - |
| composables/useOrderChime.ts | ui/feedback/OrderChime.kt (OrderChimeOverlay, OrderChimePlayer) | - |
| composables/useOrderChime.ts (late repeat), utils/webshopLate.ts (`isLateOrder`, `lateCount`, `lateChimeDue`, `LATE_CHIME_EVERY_MS`), stores/webshopOrders.ts (`lateCount`, `now`): the chime repeats every 2 minutes while an online order waited 5 minutes or more (UX audit O3) | ui/feedback/LateOrders.kt (`ringingOrderCount`, `chimeDue`, `lateSamples`, `playWaitingChime`), OrderChime.kt (OrderChimeOverlay): on Android every unanswered order rings, every 10 s (OT-D1) | - |
| components/LateOnlineBanner.vue ("N commandes en ligne attendent une réponse depuis trop longtemps" + "Voir", under the header of every staff screen but the board, UX audit O3) | ui/components/LateOnlineBanner.kt (tags `late_online_banner`, `late_online_text`, `late_online_view`), drawn by ui/scaffold/PosScaffold.kt; count in ui/scaffold/HeaderViewModel.kt (`HeaderUiState.lateOrders`, `lateNow`) | - |
| composables/useAddBeep.ts (beep on every add, C9) | ui/feedback/AddBeep.kt (AddBeepOverlay, AddBeepPlayer, `beepSamples`), AddBeepModule.kt | - |

## Differences

- **Late orders (O3).** Vue ticks a `now` ref every 5 s in the webshop store and derives `lateCount`. Compose keeps
  the store unchanged and derives the count where it is used (`ui/feedback/LateOrders.kt`: a 5 s clock that runs only
  while an unanswered order exists, so an idle board runs none). The banner count follows the logged-in operator
  (HeaderViewModel); the repeating chime is in `OrderChimeOverlay`.
- **Collecting an unpaid order (O2).** The buttons "Espèces" and "Carte" (Vue "Encaisser espèces" and "Encaisser carte") no longer sign a sale
  from the board: they open the checkout of the order (Exact pre-filled, the change, split parts), whose sale is
  `webshop_handover_order`. `WebshopOrdersStore.collectOrder` and `collectOnTerminal` are kept, tested, and unused.
- **No redirect on start.** Vue sends the operator to the login screen when there is no user. The Compose screen never
  navigates when it starts (PD205): without a user it shows an empty state (`webshop_empty`), with HubRise switched off
  and no online order to settle it says so (`webshop_off`, a text Vue does not have). A test proves that nothing is
  navigated while the screen loads with the engine closed. The root carries the tag `placeholder_webshop` (PD204: the
  tag means "feature root").
- **Channel logos (OL-D1, OL-D2).** Both UIs show the Deliveroo, Uber Eats and Takeaway.com logos (owner's decision of
  2026-12-24: the orders come through HubRise, which shows them too). Android draws them as vector drawables converted
  from the same SVG files (`WebshopChannel.kt`), each with the platform's name for a screen reader, and the Pili logo
  for the restaurant's own webshop. The source is matched whatever its case; an unknown channel is written as text.
  The logos are the only colours outside the theme tokens; the per-brand stripe colours of Vue are not ported.
- **Readable cards (2026-12-24, Android only).** No text under 20 sp: the key time in 32 sp, the number in 30, the items in
  26, buttons of 72 dp. The card names the customer, the service and the payment apart; "Accepter" carries the time it
  promises (`promisedTime`, the very value sent); the buttons of a ready unpaid order read "Carte" and "Espèces". Volt is
  kept for "Accepter" alone. Vue keeps its own layout and shares the texts.
- **Order of the cards (OL-D5, Android only).** New: oldest first; kitchen and ready: by promised time, then age; finished:
  newest first. Vue keeps the engine's order.
- **Long orders (OL-D6, Android only).** Beyond 6 items the card shows 5 and a button "Voir les 12 articles"; an item with a
  note always stays, and so do the order's note and the reasons of a review. Vue lists everything.
- **Printing a ticket again (OL-D16, Android only).** "Réimprimer" opens a dialog with the two tickets; Vue unfolds them on
  the card.
- **Empty board.** Android shows one message when no column has an order; Vue one line per column.
- **Same three columns, same buttons.** New, in the kitchen, ready (or, behind the "Terminées" button, finished). The
  column of an order, its primary action per status, the refund only for a manager, the review block, the
  banners and the alarm (5 minutes, 2 on a platform) follow the script of the Vue view one to one (`WebshopRules.kt`); the unit tests
  cover the primary action of every status.
- **Own driver on a platform order.** Both UIs show the address, the "En livraison" step and the 40-minute window on a
  delivery of the own webshop, and on a platform's when it carries an address (platforms only send one for the orders
  the restaurant delivers itself). A platform's rider keeps the short card, one finishing button and 30 minutes.
- **Platform rules.** Both UIs raise the alarm of an unanswered order after 2 minutes on a platform (5 otherwise) and
  only offer the delay when the customer can hear of it (the engine's rule by source).
- **What the audit of 2026-12-26 added (OT-D1 to D7 in `DECISIONS.md`).** On both UIs: the phone number (customer, or
  platform support with its code), the extras, the change to prepare and "Ticket cuisine non imprimé" on the card. On Android
  only: the alert over any screen with its countdown (`OnlineAlert.kt`; tags `online_alert*`), the strip under the header
  and on the login screen, the chime every 10 s (with nobody logged in for the first 10 minutes of an order only), the times beside
  "Accepter" (`accept_choices`), "Annuler" with a reason and the PIN (`webshop_cancel_order`, which has no Vue caller),
  the green, amber or red edge of a card against its promised time, and the banner of a cut link
  (`online_orders_status`, tag `webshop_link`).
- **Confirmations (added).** "Refuser" asks for a reason and a confirmation first on both UIs (the refusal goes to the
  platform and cannot be undone), and "Rembourser" asks the logged-in manager to confirm the engine's amount; the
  manager's INSZ is the one sent to `webshop_refund_order`. Without a manager nothing is sent and the warning
  `webshop_manager_needed` is shown.
- **Refuser with a reason (UX audit O1).** The dialog (`WebshopRejectDialog.vue`, `WebshopDialogs.kt` `RejectDialog`,
  state `WebshopDialog.RejectConfirm(orderId, reason)`) lists four chips (`webshop_reject_reason_*`: out of stock, too
  many orders, restaurant closed, other); the red `webshop_reject_confirm` button is disabled until one is picked, so
  the tap count is Refuser, a chip, the red button. HubRise has no reject reason field (`pos-hubrise-types` knows only the
  status `rejected`; `seller_notes` is a free note, not a reason, and is not used), so `webshop_reject_order` keeps its one argument and the reason
  stays on the till: it only gates the button. Nothing is signed, a rejected order never is. On the card "Refuser" is
  the first button of the action row, outlined red and never filled, at the other end from the
  primary action (`WebshopCard.kt`; Vue `.btn-reject`). On Android the dialog names the order (channel, number, customer, total).
- **Rights by role (UX audit L6).** Accept, refuse, collect (cash and card), complete and close need the cashier
  rights (engine `Access::Cashier`). For an Apprenti (role `waiter`; on screen "Serveur" is the role `cashier`,
  "Apprenti" the role `waiter`) these buttons are shown disabled with the line `webshop_cashier_only` ("Réservé au
  serveur ou au gérant") above the row instead of failing with `err_forbidden`. Preparing, ready and out for delivery
  stay enabled (engine `Access::Staff`). Vue reads `auth.canTakePayment` (`utils/webshopRights.ts`), Compose
  `SessionStore.canTakePayment` (`WebshopRules.cashierNoteNeeded`, `PrimaryAction.needsCashier`); the view model also
  ignores the taps. The engine still refuses a waiter.
- **Delay in a dialog.** Both UIs offer the minutes the engine lists (`delay_choices`). The chips of the kitchen cards are behind a "Retarder" button that opens a
  dialog with the promised time and the choices, each with the time it gives (one tap on a choice applies it and closes the dialog). The increments stack on the
  current promised time, as in the store (+60 is two taps on +30).
- **One action at a time.** As the `busyId` guard of Vue, a second tap while an action talks to the engine is
  ignored; the buttons of the busy card are disabled. The store adds its own lock per order.
- **Double taps (OL-D8, Android only).** A tap within 700 ms of another, or within 400 ms after the cards moved, does
  nothing.
- **An order above the visible part (OL-D9, Android only).** A column at its top stays there; a scrolled one says "1
  commande plus urgente au-dessus", and a tap goes to it.
- **Dialogs in the scaffold overlay (PD214).** The dialogs are drawn in the `overlay` slot of `PosScaffold`, inside the
  window, above the header; no `Dialog` window is used.
- **Money and time.** Order totals are the engine's `total_cents` through `formatEuro`; no amount is computed here
  (UI-PD317). The ages ("4 min"), the target and ready times are time arithmetic in Europe/Brussels through
  `PosDateTime`; the ages are refreshed every 15 s while the screen is composed.
- **Reading the list.** The list is read when the screen comes to the front with a user and HubRise visible; the store
  also follows the engine events by itself. Vue reads it on mount.
- **Names.** Item names come from `ProductNames.bilingualName`: the UI language only (user decision of 2026-10-10). The card
  can write a second language beside the name, should that setting ever return one.
- **Options (OL-D10, OL-D11).** In Chinese the menu's name of each option, else the order's text; "SANS ..." for a removed
  one and "2× ..." for one taken twice, on both UIs. Android writes the removed ones in red and never folds their item away.
- **Header light (OL-D3).** Both UIs write "En ligne" on the light; its spoken name and the device sheet say "Commandes en
  ligne".
