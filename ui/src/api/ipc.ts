import { invoke } from '@tauri-apps/api/core'
import type {
  Category,
  MenuItem,
  SoldOutItem,
  Order,
  OrderLine,
  CartLine,
  User,
  CreateOrderInput,
  AddOrderLineInput,
  PaymentPart,
  CheckoutPaymentMethod,
  EftPayment,
  PaymentTerminalStatus,
  UnsettledCardPayment,
  CheckoutResult,
  FiscalTicket,
  TicketDeliveryRequest,
  DeliveryOutcome,
  PaperOutcome,
  MailStatus,
  DeliveryView,
  SlipOutcome,
  ExportStatus,
  DiscountInput,
  DiscountResult,
  SalesReport,
} from '../types'

// Menu
export function getCategories(lang?: string): Promise<Category[]> {
  return invoke('get_categories', { lang })
}

export function getMenuItems(categoryId?: number, lang?: string): Promise<MenuItem[]> {
  return invoke('get_menu_items', { categoryId, lang })
}

// Sold out ("Épuisé"): cashier and manager.
export function listSoldOut(lang?: string): Promise<SoldOutItem[]> {
  return invoke('list_sold_out', { lang })
}

export function setSoldOut(
  menuItemId: number,
  untilEndOfDay: boolean,
  lang?: string,
): Promise<SoldOutItem[]> {
  return invoke('set_sold_out', { menuItemId, untilEndOfDay, lang })
}

export function clearSoldOut(menuItemId: number, lang?: string): Promise<SoldOutItem[]> {
  return invoke('clear_sold_out', { menuItemId, lang })
}

// Orders
export function createOrder(input: CreateOrderInput): Promise<Order> {
  return invoke('create_order', { input })
}

export function addOrderLine(input: AddOrderLineInput): Promise<OrderLine> {
  return invoke('add_order_line', { input })
}

export function removeOrderLine(lineId: number): Promise<void> {
  return invoke('remove_order_line', { lineId })
}

export function updateOrderLineQuantity(lineId: number, quantity: number): Promise<void> {
  return invoke('update_order_line_quantity', { lineId, quantity })
}

/** Set (or clear, with null or an empty text) the kitchen note of a
 * line. A note changed after the line went to the kitchen prints a note
 * slip; the answer says what became of it. Throws the error code. */
export function setLineNote(lineId: number, note: string | null): Promise<SlipOutcome> {
  return invoke('set_line_note', { lineId, note })
}

export function getOrder(orderId: number): Promise<Order> {
  return invoke('get_order', { orderId })
}

export function listOrderLines(orderId: number): Promise<OrderLine[]> {
  return invoke('list_order_lines', { orderId })
}

/** The order's lines as the cart shows them (both names, unsent quantity). */
export function listCartLines(orderId: number): Promise<CartLine[]> {
  return invoke('list_cart_lines', { orderId })
}

export function listOpenOrders(): Promise<Order[]> {
  return invoke('list_open_orders')
}

// Auth
export function login(insz: string, pin?: string): Promise<User> {
  return invoke('login', { insz, pin: pin ?? null })
}

/** Deactivates a user (manager only, never oneself). */
export function deactivateUser(insz: string): Promise<void> {
  return invoke('deactivate_user', { insz })
}

/** Ends the backend session: operator commands are refused until the
 * next login. */
export function logout(): Promise<void> {
  return invoke('logout')
}

/** What locking the screen reports: a failed registration of the open
 * order never blocks the lock, its error code comes back here. */
export interface LockOutcome {
  orderError: string | null
}

/** Lock the screen through the engine: it registers the active order,
 * closes the session (the operator stays on shift) and emits
 * `session-locked`. */
export function lockSession(): Promise<LockOutcome> {
  return invoke('lock_session')
}

/** Payload of the `session-locked` event. */
export interface SessionLocked {
  reason: 'manual' | 'idle'
  orderError: string | null
  /** The idle delay that ran out, in ms (idle locks only). */
  idleAfterMs?: number | null
}

/** Payload of the `idle-lock-warning` event: the time left before the
 * engine's idle lock when the warning starts, or `null` when the operator
 * was active again and the warning is over. */
export interface IdleLockWarning {
  lockInMs: number | null
}

/** First login of a user without a PIN (required for a manager):
 * stores the chosen PIN and opens the session in one step. */
export function loginWithNewPin(insz: string, newPin: string): Promise<User> {
  return invoke('login_with_new_pin', { insz, newPin })
}

/** Another user's PIN needs the manager's own (`operatorPin`). */
export function setPin(insz: string, newPin: string, operatorPin?: string): Promise<void> {
  return invoke('set_pin', { insz, newPin, operatorPin })
}

export function listUsers(): Promise<User[]> {
  return invoke('list_users')
}

/** A new manager needs `initialPin` and the creating manager's `operatorPin`. */
export function createUser(input: {
  insz: string
  name: string
  role: string
  initialPin?: string
  operatorPin?: string
  /** Role must be `waiter`; no PIN is stored. */
  presenceOnly?: boolean
}): Promise<User> {
  return invoke('create_user', { input })
}

// Print
// print_receipt and open_drawer are no longer registered IPC commands:
// removed as SCE 2.0 loopholes (print_receipt let a screen print a
// second ORIGINAL, and open_drawer opened the drawer without a signed
// F event). The only way to print an original is
// print_missing_original; the drawer only opens via
// open_drawer_fiscal, or backend-side on cash sales/refunds.
export function checkPrinter(): Promise<boolean> {
  return invoke('check_printer')
}

/** `null` when the terminal has no separate kitchen printer. */
export function checkKitchenPrinter(): Promise<boolean | null> {
  return invoke('check_kitchen_printer')
}

// Checkout
export function checkout(
  orderId: number,
  payments: PaymentPart[],
  delivery?: TicketDeliveryRequest,
): Promise<CheckoutResult> {
  return invoke('checkout', { orderId, payments, delivery })
}

// Linked card payment terminal (EFT): only with a payment_terminal in pos.json
// (see PosSettings.paymentTerminal).

/** Charge `amountCents` of the order on the terminal; resolves with the payment whatever
 * the terminal said (approved, declined, cancelled, unknown). Rejects when nothing was charged. */
export function eftPay(orderId: number, amountCents: number): Promise<EftPayment> {
  return invoke('eft_pay', { orderId, amountCents })
}

/** Ask the terminal to stop the payment in progress (a request, not a guarantee). */
export function eftAbort(): Promise<void> {
  return invoke('eft_abort')
}

/** Ask the terminal where a `sent` or `unknown` payment stands. */
export function eftCheck(id: number): Promise<EftPayment> {
  return invoke('eft_check', { id })
}

/** An order's approved payments not yet settled and those still waiting for an answer, oldest first. */
export function listEftPayments(orderId: number): Promise<EftPayment[]> {
  return invoke('list_eft_payments', { orderId })
}

/** Whether the linked terminal answers. Charges nothing; "busy" (and connected) while a payment runs. */
export function checkPaymentTerminal(): Promise<PaymentTerminalStatus> {
  return invoke('check_payment_terminal')
}

/** The approved card payments of every order that no sale has settled yet, oldest first: money taken that no ticket records. */
export function listUnsettledCardPayments(): Promise<UnsettledCardPayment[]> {
  return invoke('list_unsettled_card_payments')
}

/** Close an order the customer left without paying (manager, PIN):
 * the sale is signed with no payment line (UC4109). */
export function closeUnpaid(orderId: number, insz: string, pin: string): Promise<CheckoutResult> {
  return invoke('close_unpaid', { orderId, insz, pin })
}

/** One line of a signed sale's payments (command `list_sale_payments`). */
export interface SalePaymentLine {
  /** Position in the sale's payment lines: the index to correct. */
  index: number
  /** CASH, CARD_DEBIT, CHEQUE_MEAL, ... */
  paymentType: string
  name: string
  amountCents: number
  /** AUTOMATIC: a card the linked terminal took (never corrected). */
  inputMethod: 'MANUAL' | 'AUTOMATIC'
  /** PAYMENT, or ROUNDING (the cash rounding, not a payment). */
  amountType: 'PAYMENT' | 'ROUNDING'
  brand: string | null
}

/** The correction a sale already has. */
export interface CorrectionDone {
  fromType: string
  toType: string
  amountCents: number
  at: string
}

/** A signed sale's payment lines and whether one can be corrected. */
export interface SalePayments {
  fiscalEventId: number
  ticketNumber: number
  totalCents: number
  lines: SalePaymentLine[]
  correctable: boolean
  /** Why not, as an engine error code, when `correctable` is false. */
  refusal: string | null
  corrected: CorrectionDone | null
}

/** The payment lines of a signed sale and whether one can be corrected (manager). */
export function listSalePayments(fiscalEventId: number): Promise<SalePayments> {
  return invoke('list_sale_payments', { fiscalEventId })
}

/** Correct the method of one payment line of a sale signed today (event F), confirmed by the manager's PIN. A refusal comes back as `success: false` with its error code. */
export function correctPayment(
  fiscalEventId: number,
  lineIndex: number,
  method: CheckoutPaymentMethod,
  insz: string,
  pin: string,
): Promise<{ success: boolean; error: string | null }> {
  return invoke('correct_payment', { fiscalEventId, lineIndex, method, insz, pin })
}

/** The engine's reading of the FDM (event "fdm-status", commands
 * `fdm_health` and `fdm_check_now`). The engine classifies the FDM
 * status; the UI only shows it. */
export interface FdmHealth {
  /** The FDM answered and is neither blocked nor uninitialised. */
  connected: boolean
  /** The FDM answered at all (false on a transport failure). */
  answered: boolean
  severity: 'blocking' | 'warning' | 'info'
  code: string | null
  /** The FDM asks the POS to keep showing the message. */
  mandatory: boolean
  /** RFC 3339 */
  checkedAt: string
  /** RFC 3339, when the monitor checks next; null when it does not say. */
  nextCheckAt: string | null
}

/** The last reading of the engine's FDM monitor, null before the first. */
export function fdmHealth(): Promise<FdmHealth | null> {
  return invoke('fdm_health')
}

/** Check the FDM at once (also without a session); the monitor is rescheduled. */
export function fdmCheckNow(): Promise<FdmHealth> {
  return invoke('fdm_check_now')
}

/** Still a valid command; the UI no longer calls it (the engine monitors the FDM). */
export function checkFdmStatus(): Promise<unknown> {
  return invoke('check_fdm_status')
}

// ── Ticket delivery (paper / email / both) ──────────────────────────

export function checkMailStatus(): Promise<MailStatus> {
  return invoke('check_mail_status')
}

export function listTicketDeliveries(limit?: number): Promise<DeliveryView[]> {
  return invoke('list_ticket_deliveries', { limit })
}

/** The backend rebuilds the ticket from the archive. */
export function printMissingOriginal(fiscalEventId: number): Promise<void> {
  return invoke('print_missing_original', { fiscalEventId })
}

// ── Nightly export (manager only) ───────────────────────────────────

/** The nightly export state: configuration, last export and upload,
 * the outbox. Needs an admin session. */
export function exportStatus(): Promise<ExportStatus> {
  return invoke('export_status')
}

/** Make the pending exports due now and return at once; read
 * `exportStatus()` afterwards. Needs an admin session. */
export function exportRunNow(): Promise<ExportStatus> {
  return invoke('export_run_now')
}

// Settings
export interface PosSettings {
  trainingMode: boolean
  printerAddress: string | null
  fdmUrl: string
  posId: string
  terminalId: string
  restaurantName: string
  language: string
  /** Software version declared to the FDM (AM Art. 47), e.g. pili-pos/1.0.0. */
  posSwVersion: string
  /** What the FDM would refuse in pos.json; empty when usable. */
  configProblems: string[]
  /** Kind of the linked card payment terminal (as in pos.json); absent when cards are typed by hand. */
  paymentTerminal?: string
  /** pos.json has a `scale` section: products sold by weight can be sold. */
  scaleConfigured?: boolean
  /** A takeaway may go to the kitchen before it is paid ("payer au retrait"). */
  takeawayPayOnCollection?: boolean
}

export function getSettings(): Promise<PosSettings> {
  return invoke('get_settings')
}

export function setTrainingMode(enabled: boolean, operatorPin?: string): Promise<boolean> {
  return invoke('set_training_mode', { enabled, operatorPin: operatorPin ?? null })
}

// Tables
export interface TableInfo {
  tableNumber: number
  /** The zone letters of the table in the plan ("A"), null on a plan without letters. */
  zone: string | null
  /** The name a manager gave the zone ("Salle"), if any. */
  zoneName: string | null
  /** How the table is written on screen: "A-19" in a zone, "19" without one. */
  label: string
  /** The initial of the user who opened the order, when the table is occupied. */
  openedByInitial: string | null
  /** The covers (guests) set on the order, when the table is occupied and they were set. */
  covers: number | null
  orderId: number | null
  totalCents: number
  lineCount: number
  status: string
  /** When the table's order was opened (UTC). */
  openedAt: string | null
  /** A provisional bill was printed and the order has not changed since. */
  preBillPrinted: boolean
}

export function listTables(): Promise<TableInfo[]> {
  return invoke('list_tables')
}

/** An open takeaway with lines: a direct sale not paid yet (FAQ Q205). */
export interface TakeawayInfo {
  orderId: number
  totalCents: number
  lineCount: number
  createdAt: string
  /** The number of the day (61), when the takeaway has one. */
  number: number | null
  /** `E-61`. */
  label: string | null
  /** The customer name, when the operator entered one. */
  customerName: string | null
  /** Sent to the kitchen, paid when the customer collects it. */
  payOnCollection: boolean
  /** When the customer comes (`HH:MM`), if known. */
  pickupTime: string | null
}

export function listOpenTakeaways(): Promise<TakeawayInfo[]> {
  return invoke('list_open_takeaways')
}

export type LeaveReason = 'navigate' | 'switch_order' | 'send_to_kitchen'

/** The operator leaves the order: the engine registers what was ordered
 * (event P) for an open dine-in order and does nothing otherwise. Throws
 * the error code on failure. */
export function leaveOrder(orderId: number, reason: LeaveReason): Promise<SlipOutcome> {
  return invoke('leave_order', { orderId, reason })
}

/** Tell the engine which order the operator is working on (null: none). */
export function setActiveOrder(orderId: number | null): Promise<void> {
  return invoke('set_active_order', { orderId })
}

/** Register (event P) what was ordered at a table since the last
 * registration, then print it on the bar / kitchen slip. No-op when
 * nothing changed. */
export function signTableOrder(orderId: number): Promise<SlipOutcome> {
  return invoke('sign_table_order', { orderId })
}

/** Pre-bill; its new lines go to the bar / kitchen slip first. */
export function signPreBill(orderId: number): Promise<SlipOutcome> {
  return invoke('sign_pre_bill', { orderId })
}

/** What moving an order to another table did. */
export interface TableTransferResult {
  orderId: number
  fromTable: number
  toTable: number
  /** The bar / kitchen slip of what was registered before the move. */
  kitchenSlip: SlipOutcome
  /** The notice that the order moved. */
  transferSlip: SlipOutcome
}

/** Move the open order of a table to a free table (event P, cost center
 * change). Entries not yet registered are sent first. Throws the error
 * code on a refusal. */
export function transferTable(orderId: number, toTable: number): Promise<TableTransferResult> {
  return invoke('transfer_table', { orderId, toTable })
}

/** Give a discount on an open till order (manager, PIN): a percent, an
 * amount or the whole order off, or one line for free. A table already
 * registered gets its P signed at once. Throws the error code. With a null
 * `pin` the PIN the manager gave for an earlier discount of this order
 * less than two minutes ago stands in, else `pin_required` is thrown. */
export function applyDiscount(
  orderId: number,
  input: DiscountInput,
  insz: string,
  pin: string | null,
): Promise<DiscountResult> {
  return invoke('apply_discount', { orderId, input, insz, pin })
}

/** Remove the order discount (no `lineId`) or the free line `lineId`
 * (manager, PIN or the kept PIN, as for `applyDiscount`). */
export function removeDiscount(
  orderId: number,
  lineId: number | null,
  insz: string,
  pin: string | null,
): Promise<DiscountResult> {
  return invoke('remove_discount', { orderId, lineId, insz, pin })
}

// Reports
export interface ReportResult {
  success: boolean
  reportType: string
  reportNo: number | null
  error: string | null
  /** What the printer made of the paper; null when nothing was signed. */
  paper: PaperOutcome | null
}

export function generateXReport(employeeInsz: string): Promise<ReportResult> {
  return invoke('generate_x_report', { employeeInsz })
}

export function generateZReport(employeeInsz: string): Promise<ReportResult> {
  return invoke('generate_z_report', { employeeInsz })
}

/** The non-fiscal sales report of the booking dates `fromDate..=toDate` (YYYY-MM-DD, 92 days at
 * most). Manager only; signs nothing. */
export function salesReport(fromDate: string, toDate: string): Promise<SalesReport> {
  return invoke('sales_report', { fromDate, toDate })
}

/** Print the same report on the ticket printer. */
export function printSalesReport(fromDate: string, toDate: string): Promise<void> {
  return invoke('print_sales_report', { fromDate, toDate })
}

export function generateUserXReport(employeeInsz: string): Promise<ReportResult> {
  return invoke('generate_user_x_report', { employeeInsz })
}

export interface ZReportSummary {
  id: number
  reportDate: string
  sequenceNumber: number
  createdAt: string
  fiscalEventId: number | null
  /** The user report signed with it (M184), reprinted by itself. */
  userFiscalEventId: number | null
}

export function listZReports(): Promise<ZReportSummary[]> {
  return invoke('list_z_reports')
}

export function needsZReport(): Promise<boolean> {
  return invoke('needs_z_report')
}

// Copy
export interface CopyResult {
  success: boolean
  error: string | null
  /** The copy ticket, when the original event had an order to show. */
  ticket: FiscalTicket | null
  /** Archive id of the signed C event. */
  fiscalEventId: number | null
  /** How the copy reached the customer (paper and/or email). */
  delivery: DeliveryOutcome | null
  /** The paper of a report's or an invoice's copy, which has no `delivery`. */
  paper: PaperOutcome | null
}

export function copyTicket(
  fiscalEventId: number,
  employeeInsz: string,
  delivery?: TicketDeliveryRequest,
): Promise<CopyResult> {
  return invoke('copy_ticket', { fiscalEventId, employeeInsz, delivery })
}

/** A ticket a customer received, offered for a copy (event C). */
export interface CopyableTicket {
  fiscalEventId: number
  /** N (sale or refund), P (pre-bill) or T (training). */
  eventLabel: 'N' | 'P' | 'T'
  ticketNumber: number
  tableNumber: number | null
  /** The ticket's own total; negative for a refund. */
  totalCents: number
  createdAt: string
  /** How it was paid; empty when nothing was paid. Shown on Android only so far. */
  paymentMethods?: ('cash' | 'card' | 'other')[]
}

export function listCopyableTickets(limit?: number): Promise<CopyableTicket[]> {
  return invoke('list_copyable_tickets', { limit })
}

export function listFiscalEvents(limit?: number): Promise<Record<string, unknown>[]> {
  return invoke('list_fiscal_events', { limit })
}

// ── Refund ──────────────────────────────────────────────────────

export interface RefundableEvent {
  fiscalEventId: number
  ticketNumber: number
  orderId: number
  tableNumber: number | null
  totalCents: number
  createdAt: string
}

export function listRefundableEvents(limit?: number): Promise<RefundableEvent[]> {
  return invoke('list_refundable_events', { limit: limit ?? 20 })
}

/** A ticket of the archive found by the number printed on it (UX audit R2). */
export interface TicketMatch {
  fiscalEventId: number
  /** N (sale or refund), P (pre-bill) or T (training). */
  eventLabel: 'N' | 'P' | 'T'
  ticketNumber: number
  tableNumber: number | null
  /** The ticket's own total; negative for a refund. */
  totalCents: number
  createdAt: string
  isRefund: boolean
  /** Set when the customer received the ticket: it can be copied. */
  copyable: CopyableTicket | null
  /** Set when the sale can be refunded, at least in part. */
  refundable: RefundableEvent | null
  /** The engine's error code that refuses the refund of a sale, as the refund itself gives it. */
  refundBlocked: string | null
}

/** The tickets that carry the number, newest first; none means not found. */
export interface TicketLookup {
  number: number
  matches: TicketMatch[]
}

/** Find a ticket of the whole archive by its printed number (managers only). */
export function findTicketByNumber(number: number): Promise<TicketLookup> {
  return invoke('find_ticket_by_number', { number })
}

export interface RefundItem {
  menuItemId: number
  quantity: number
  /** The original sale's line (a product may be sold at several prices). */
  lineId?: number
}

/** One sold line of a sale, with what can still be refunded of it. */
export interface RefundPreviewLine {
  lineId: number
  menuItemId: number
  soldQuantity: number
  remainingQuantity: number
}

/** One requested line as the refund would sign it (positive: what goes back). */
export interface RefundPreviewItem {
  lineId: number
  quantity: number
  /** Before the discounts. */
  grossCents: number
  /** The line's discounts given back (negative, or 0). */
  discountCents: number
}

/** What the cash refund of the requested lines would sign, computed by the refund itself. */
export interface RefundPreview {
  lines: RefundPreviewLine[]
  items: RefundPreviewItem[]
  /** The signed transaction total (negative). */
  totalCents: number
  roundingCents: number
  /** What leaves the drawer, rounding included (positive). */
  cashOutCents: number
  /** The error code the refund of these lines would give; then the amounts are 0. */
  error: string | null
}

/** Preview a cash refund (managers only): nothing is signed or kept. */
export function refundPreview(
  originalFiscalEventId: number,
  items: RefundItem[],
): Promise<RefundPreview> {
  return invoke('refund_preview', { originalFiscalEventId, items })
}

export function refundCheckout(
  originalFiscalEventId: number,
  items: RefundItem[],
  employeeInsz: string,
  delivery?: TicketDeliveryRequest,
): Promise<CheckoutResult> {
  return invoke('refund_checkout', { originalFiscalEventId, items, employeeInsz, delivery })
}

// ── Social (Event S - ONSS clock in/out) ────────────────────────────

export interface SocialResult {
  success: boolean
  error: string | null
}

/** Raised by the engine when the clock-in it does itself after a login
 * was not registered (event `presence-failed`). */
export interface PresenceFailed {
  insz: string
  clockIn: boolean
  error: string
}

/** Raised by the engine when a clock-in queued by a login is registered
 * (event `presence-registered`): the failure toast of `insz` goes away. */
export interface PresenceRegistered {
  insz: string
}

/** End the employee's shift from the login screen: the engine checks the
 * PIN (a refused PIN is thrown, as for a login), signs the clock-out and
 * always ends the session. */
export function endShift(insz: string, pin?: string): Promise<SocialResult> {
  return invoke('end_shift', { insz, pin: pin ?? null })
}

/** Tell the engine the operator touched the screen: it owns the idle lock. */
export function userActivity(): Promise<void> {
  return invoke('user_activity')
}

export function workIn(employeeInsz: string): Promise<SocialResult> {
  return invoke('work_in', { employeeInsz })
}

export function workOut(employeeInsz: string): Promise<SocialResult> {
  return invoke('work_out', { employeeInsz })
}

/** A manager registers another employee's arrival (S event of the employee).
 * Refusals are thrown error codes; an FDM failure is `success: false`. */
export function clockInEmployee(employeeInsz: string): Promise<SocialResult> {
  return invoke('clock_in_employee', { employeeInsz })
}

/** A manager registers another employee's departure. */
export function clockOutEmployee(employeeInsz: string): Promise<SocialResult> {
  return invoke('clock_out_employee', { employeeInsz })
}

/** An employee on shift: clocked in, not yet clocked out. */
export interface OpenShift {
  userInsz: string
  /** UTC, RFC 3339. */
  startedAt: string
}

export function listOpenShifts(): Promise<OpenShift[]> {
  return invoke('list_open_shifts')
}

// ── Staff badges (NFC or USB reader) ────────────────────────────────

export type BadgeReader = 'off' | 'nfc' | 'usb'

/** The reader setting, as the screens read it (no personal data). */
export interface BadgeSettings {
  reader: BadgeReader
  loginEnabled: boolean
  wedgeMaxGapMs: number
  wedgeMinLen: number
  wedgeMaxLen: number
  /** True after the badge key changed, until a badge is linked again. */
  relinkNeeded: boolean
}

export interface BadgeSettingsInput {
  reader: BadgeReader
  loginEnabled: boolean
  wedgeMaxGapMs: number
  wedgeMinLen: number
  wedgeMaxLen: number
}

/** An active badge in the manager's list (never the badge number). */
export interface ActiveBadge {
  insz: string
  name: string
  /** UTC, `YYYY-MM-DD HH:MM:SS`. */
  linkedAt: string
  linkedBy: string
  linkedByName: string | null
}

export interface BadgeLogEntry {
  /** `link`, `revoke` or `settings`. */
  action: 'link' | 'revoke' | 'settings'
  insz: string | null
  name: string | null
  by: string | null
  byName: string | null
  /** UTC, `YYYY-MM-DD HH:MM:SS`. */
  at: string
  /** Revoke: the reason; settings: the new values as JSON. */
  detail: string | null
}

export interface BadgeOverview {
  badges: ActiveBadge[]
  log: BadgeLogEntry[]
}

export interface BadgeLink {
  insz: string
  name: string
  linkedAt: string
}

export type BadgeOutcomeKind =
  | 'ignored'
  | 'clock_in'
  | 'clock_out'
  | 'presence_failed'
  | 'logged_in'
  | 'pin_required'

/** What a scan did. Refusals are thrown error codes, not outcomes. */
export interface BadgeOutcome {
  kind: BadgeOutcomeKind
  insz: string | null
  name: string | null
  /** RFC 3339 UTC time of a registered presence. */
  at: string | null
  /** The FDM text of `presence_failed`. */
  error: string | null
  /** The session opened by `logged_in`. */
  user: User | null
}

/** The badge reader setting. No session needed (the login screen reads it). */
export function getBadgeSettings(): Promise<BadgeSettings> {
  return invoke('get_badge_settings')
}

/** Change the badge reader setting (managers only, logged). */
export function setBadgeSettings(input: BadgeSettingsInput): Promise<BadgeSettings> {
  return invoke('set_badge_settings', { input })
}

/** The active badges and the latest log rows (managers only). */
export function listBadges(): Promise<BadgeOverview> {
  return invoke('list_badges')
}

/** Link a badge to an employee: a manager, confirmed by their own PIN. */
export function linkBadge(
  employeeInsz: string,
  token: string,
  operatorPin?: string,
): Promise<BadgeLink> {
  return invoke('link_badge', { employeeInsz, token, operatorPin: operatorPin ?? null })
}

/** Remove an employee's badge (managers only, no PIN). */
export function revokeBadge(employeeInsz: string): Promise<void> {
  return invoke('revoke_badge', { employeeInsz })
}

/** A badge scan: the engine decides (presence, login or a PIN request).
 * `endShift` is true while the login screen is in its end-of-shift mode. */
export function badgeTap(token: string, endOfShift: boolean): Promise<BadgeOutcome> {
  return invoke('badge_tap', { token, endShift: endOfShift })
}

// ── Financial (Event F - cash in/out, drawer) ───────────────────────

export interface FinancialResult {
  success: boolean
  error: string | null
  /** The retry of an operation whose answer was lost: already signed, nothing signed again. */
  recovered?: boolean
}

/**
 * `openDrawer` also opens the drawer once, after the movement is signed (the movement is
 * the only signed event: FAQ Q405 needs no signDrawerOpen with a signMoneyInOut). A count of
 * the drawer (`declaration`) never opens it.
 */
export function moneyInOut(
  employeeInsz: string,
  amountCents: number,
  direction: 'in' | 'out' | 'declaration',
  reason: string,
  openDrawer = false,
): Promise<FinancialResult> {
  return invoke('money_in_out', { employeeInsz, amountCents, direction, reason, openDrawer })
}

export function openDrawerFiscal(employeeInsz: string): Promise<FinancialResult> {
  return invoke('open_drawer_fiscal', { employeeInsz })
}

// ── Online orders (through pili-api) ────────────────────────────────

export interface WebshopOption {
  /** Without its own "sans" when `removed`. */
  name: string
  /** The menu's Chinese for it, if any. */
  name_zh: string | null
  /** How many times it was taken for one unit of the item, at least 1. */
  quantity: number
  /** Taken out by the customer: never to be shown as an ordered option. */
  removed: boolean
}

export interface WebshopOrderItem {
  product_name: string
  quantity: number
  unit_price_cents: number
  line_total_cents: number
  options: WebshopOption[]
  customer_notes: string | null
  /** Chinese name of the matching menu product, if any. */
  product_name_zh: string | null
}

/** One extra of an online order, in the languages of the staff. */
export interface ExtraLabel {
  name: string
  name_zh: string
  name_en: string
}

export interface WebshopOrderSummary {
  id: number
  hubrise_order_id: string | null
  /** The number the customer and the driver know. */
  order_number: string | null
  status: string
  hubrise_status: string | null
  source: string
  service_type: string | null
  total_cents: number
  created_at: string
  items: WebshopOrderItem[]
  customer_notes: string | null
  customer_name: string | null
  confirmed_time: string | null
  /** The customer's number on a webshop order, the platform's support on a platform's. */
  customer_phone?: string | null
  /** The code to give when calling the platform's support. */
  phone_access_code?: string | null
  /** What the customer asked for with the order (chopsticks, sauce). */
  extras?: ExtraLabel[]
  /** What the customer pays with and the change to prepare, on an order still to be paid in cash. */
  cash_tendered_cents?: number | null
  cash_change_cents?: number | null
  /** The minutes "Retarder" may add; empty when the source hears of no other time. */
  delay_choices?: number[]
  /** The kitchen slip of an order in hand did not come out. */
  kitchen_slip_missing?: boolean
  /** The time the customer asked for, null for as soon as possible. */
  requested_time: string | null
  customer_address_1: string | null
  customer_address_2: string | null
  customer_postal_code: string | null
  customer_city: string | null
  /** The fiscal side of the order, once resolved against the menu. */
  webshop?: WebshopState | null
}

/** Why an order cannot be accepted as it is (`code` plus details). */
export interface WebshopAttention {
  code: string
  [detail: string]: unknown
}

export interface WebshopState {
  order_id: number
  hubrise_order_id: string
  channel: string
  channel_kind: 'platform' | 'webshop' | null
  service_type: string | null
  payment_mode: 'prepaid' | 'unpaid' | null
  payment_type: 'APP' | 'ONLINE' | null
  /** pending, signing, signed_p, signed_n, voided, rejected,
   * refund_pending, cancel_pending, refunded, closed */
  fiscal_state: string
  resolution: 'ok' | 'needs_review'
  attention: WebshopAttention[]
  warnings: WebshopAttention[]
}

export interface WebshopAcceptResult {
  fiscal_state: string
  fiscal_event_id: number
  sale: CheckoutResult | null
  kitchen_printed: boolean
}

/** Sign an online order: N if prepaid, P if unpaid. */
export function webshopAcceptOrder(
  orderId: number,
  confirmedTime?: string,
): Promise<WebshopAcceptResult> {
  return invoke('webshop_accept_order', {
    req: { order_id: orderId, confirmed_time: confirmedTime ?? null },
  })
}

/** Reject an online order (never signed). `reason`, when staff typed one (200 characters at
 * most), goes to pili-api. */
export function webshopRejectOrder(orderId: number, reason?: string): Promise<void> {
  return invoke('webshop_reject_order', { orderId, reason: reason ?? null })
}

/** Collect an unpaid order: the sale N closes its P. `delivery` is the ticket medium asked at
 * the checkout (paper when none). */
export function webshopHandoverOrder(
  orderId: number,
  payments: PaymentPart[],
  delivery?: TicketDeliveryRequest,
): Promise<CheckoutResult> {
  return invoke('webshop_handover_order', {
    req: { order_id: orderId, payments, ...(delivery ? { delivery } : {}) },
  })
}

/** Hand over a prepaid order (its sale is already signed). */
export function webshopCompleteOrder(orderId: number): Promise<void> {
  return invoke('webshop_complete_order', { orderId })
}

/** A manager refunds an order cancelled after its sale. */
export function webshopRefundOrder(orderId: number, employeeInsz: string): Promise<CheckoutResult> {
  return invoke('webshop_refund_order', {
    req: { order_id: orderId, employee_insz: employeeInsz },
  })
}

/** Close an unpaid order cancelled after its P (N at 0,00 EUR). */
export function webshopCloseCancelledOrder(orderId: number): Promise<CheckoutResult> {
  return invoke('webshop_close_cancelled_order', { orderId })
}

/** The health of the pili-api link (`pos_pili_api::sync_state::Health`). */
export interface PiliApiHealth {
  order_seq: number
  last_ok_at: string | null
  last_error: string | null
  auth_error_at: string | null
  catalog_exported_at: string | null
  catalog_version: string | null
  catalog_export_error: string | null
}

/** The online orders link, for the status light and Settings. */
export interface OnlineOrdersStatus {
  /** The installation has a `pili_api` section in pos.json. */
  configured: boolean
  /** pili-api refused the token since the last good answer. */
  auth_error: boolean
  sync: PiliApiHealth
  outbox: { pending: number; parked: number }
  outbox_error: string | null
  /** Orders pili-api sent that the POS could not read or store. */
  failed_orders: number
  /** Online orders still waiting for staff after 5 minutes. */
  stale_orders: number
}

export function onlineOrdersStatus(): Promise<OnlineOrdersStatus> {
  return invoke('online_orders_status')
}

/** Pull the online orders now; answers how many orders the pass read. */
export function pullOnlineOrders(): Promise<number> {
  return invoke('pull_online_orders')
}

/** What one "Synchroniser le menu" pass did (sync_catalog_now, managers only). */
export interface CatalogSyncOutcome {
  /** The whole menu went as the first catalog. */
  baseline_sent: boolean
  /** POS changes pili-api answered: applied, superseded or invalid. */
  sent: number
  applied_remote: number
  superseded: number
  invalid: number
  /** Dashboard changes judged here: applied, kept local, held or rejected. */
  received: number
  applied_local: number
  kept_local: number
  held: number
  rejected: number
  /** POS changes still waiting to be sent. */
  pending: number
  /** pili-api already had a menu and the POS merged it in this pass. */
  snapshot_applied: boolean
  /** Fields of that menu where the POS's later value won (pushed). */
  snapshot_kept_local: number
  /** POS entries it did not hold, sent as new entries. */
  snapshot_pushed_creates: number
  /** Where the first sync stands after the pass. */
  baseline: 'none' | 'pending_pull' | 'done'
  /** The first sync was completed by this pass ("Première synchronisation faite"). */
  first_sync_done: boolean
  /** POS changes held until the owner links their entry in the dashboard. */
  waiting_link: number
  /** The publish of the merged catalog this press asked for, as pili-api answered it. */
  publish: CatalogPublishState | null
  /** Why no publish was asked for: the first sync (made now or not done) or an incomplete pass. */
  publish_skipped: 'first_sync' | 'incomplete' | null
  /** When the pass did not go through entirely: `hubrise_unreachable` (the network),
   * `catalog_sync_refused` (a 4xx), `catalog_sync_held` (429, 413, nothing settled) or
   * `catalog_sync_failed` (anything else); with the detail. */
  error: string | null
  error_detail: string | null
}

/** One menu change that did not take, on either side. */
export interface RefusedCatalogChange {
  origin: 'pos' | 'dashboard'
  entity: 'category' | 'item' | 'group' | 'option'
  key: string
  name: string | null
  /** `price_cents`, `names.fr`, ..., `_create` for a whole new entry. */
  field: string
  /** JSON text, cut; null for a `_create`. */
  value: string | null
  outcome: 'superseded' | 'invalid'
  reason: string | null
  at: string | null
}

/** The last publish of the merged catalog to the platforms a manager asked for. */
export interface CatalogPublishState {
  request_id: string
  requested_by: string
  /** SQLite UTC. */
  requested_at: string
  /** `sending`: not delivered, it goes again on the next press. */
  state: 'sending' | 'queued' | 'held' | 'published' | 'failed'
  reason: string | null
  publish_id: string | null
  changes_version: number | null
  /** pili-api's time (RFC 3339). */
  published_at: string | null
  error: string | null
  error_code: string | null
  checked_at: string | null
}

/** An entry waiting for a manual link in the dashboard. */
export interface CatalogWaitingEntry {
  entity: 'category' | 'item' | 'group' | 'option'
  key: string
  name: string | null
  message: string | null
}

/** The menu sync panel (catalog_sync_status, managers). */
export interface CatalogSyncStatus {
  /** The installation has a `pili_api` section: the panel is shown. */
  configured: boolean
  baseline: 'none' | 'pending_pull' | 'done'
  pending: number
  /** The last push or pull that went through (SQLite UTC). */
  last_sync_at: string | null
  /** `hubrise_not_connected`, else with the detail `hubrise_unreachable` (the network),
   * `catalog_sync_refused`, `catalog_sync_held` or `catalog_sync_failed`. */
  error: string | null
  error_detail: string | null
  held: number
  rejected: number
  /** The latest 20, newest first. */
  refused: RefusedCatalogChange[]
  /** POS changes held until the owner links their entry in the dashboard. */
  waiting_link: number
  /** The entries waiting for that link (at most 20). */
  waiting_keys: CatalogWaitingEntry[]
  /** The last publish a manager asked for. */
  publish: CatalogPublishState | null
}

/** Sync the menu with pili-api now: push, then the dashboard's changes, then (once the first sync
 * is done and everything went out) ask pili-api to publish the merged menu to the platforms.
 * Managers only; works with online orders switched off. (`export_catalog` stays in the engine
 * for older clients.) */
export function syncCatalogNow(): Promise<CatalogSyncOutcome> {
  return invoke('sync_catalog_now')
}

export function catalogSyncStatus(): Promise<CatalogSyncStatus> {
  return invoke('catalog_sync_status')
}

/** How a HubRise channel is signed. */
export interface HubriseChannel {
  channel: string
  kind: 'platform' | 'webshop'
  payment_type: 'APP' | 'ONLINE'
  charge_policy: 'include' | 'exclude'
}

export function hubriseListChannels(): Promise<HubriseChannel[]> {
  return invoke('hubrise_list_channels')
}

/** Returns how many waiting orders now resolve cleanly. */
export function hubriseSetChannel(channel: HubriseChannel): Promise<number> {
  return invoke('hubrise_set_channel', { channel })
}

export function hubriseListWebshopOrders(): Promise<WebshopOrderSummary[]> {
  return invoke('hubrise_list_webshop_orders')
}

export function hubrisePatchOrderStatus(hubriseOrderId: string, newStatus: string): Promise<void> {
  return invoke('hubrise_patch_order_status', {
    req: { hubrise_order_id: hubriseOrderId, new_status: newStatus },
  })
}

export function hubriseSetConfirmedTime(
  hubriseOrderId: string,
  confirmedTime: string,
): Promise<void> {
  return invoke('hubrise_set_confirmed_time', {
    req: {
      hubrise_order_id: hubriseOrderId,
      confirmed_time: confirmedTime,
    },
  })
}

export function printWebshopKitchen(orderId: number): Promise<void> {
  return invoke('print_webshop_kitchen', { orderId })
}

export function printWebshopCustomer(orderId: number): Promise<void> {
  return invoke('print_webshop_customer', { orderId })
}

// Remote support (commands/support.rs)

export interface SupportStatus {
  /** RustDesk is installed on this terminal. */
  available: boolean
  running: boolean
  /** Name of the manager who started the running session. */
  startedBy: string | null
  /** RFC 3339, UTC. */
  startedAt: string | null
}

export function remoteSupportStatus(): Promise<SupportStatus> {
  return invoke('remote_support_status')
}

/** Start a session: the logged-in manager, confirmed by their PIN. */
export function startRemoteSupport(insz: string, pin: string): Promise<SupportStatus> {
  return invoke('start_remote_support', { insz, pin })
}

/** Whether a session runs, for the login screen (no login needed). */
export interface SupportRunning {
  running: boolean
  /** RFC 3339, UTC. */
  startedAt: string | null
}

export function remoteSupportRunning(): Promise<SupportRunning> {
  return invoke('remote_support_running')
}

/** Anyone may stop a session, logged in or not. */
export function stopRemoteSupport(): Promise<SupportStatus> {
  return invoke('stop_remote_support')
}

/** One change of the HubRise switch (`integration_switch_log`). */
export interface SwitchChange {
  enabled: boolean
  /** `config`: pos.json; `admin`: Settings. */
  source: 'config' | 'admin'
  changed_by: string | null
  changed_at: string
}

/** Whether the HubRise integration runs on this installation. */
export interface Integrations {
  hubrise_enabled: boolean
  /** Online orders still to settle (the board stays reachable). */
  online_orders_open: number
  hubrise_log: SwitchChange[]
}

export function getIntegrations(): Promise<Integrations> {
  return invoke('get_integrations')
}

/** Admins only; switching off waits until every online order is settled. */
export function setHubriseEnabled(enabled: boolean): Promise<Integrations> {
  return invoke('set_hubrise_enabled', { enabled })
}

/** One change of the table plan. */
export interface TablePlanChange {
  plan: string
  /** The zone names the plan had then ("A · Salle, B · Terrasse"), empty for none. */
  zone_names: string
  source: 'config' | 'admin'
  changed_by: string | null
  changed_at: string
}

/** One zone of the plan ("A 1-20"): its letters, its name if a manager gave one, its tables. */
export interface TableZone {
  letter: string
  name: string | null
  numbers: number[]
}

/** The table numbers in use, as ranges ("1-12, 20-25", "A 1-20, B 21-40"), and their zones. */
export interface TablePlan {
  plan: string
  table_count: number
  /** The names of the zones, canonical form ("A · Salle, B · Terrasse"); empty for none. */
  zone_names: string
  /** The zones of the plan in alphabetical order; none on a plan without letters. */
  zones: TableZone[]
  log: TablePlanChange[]
}

export function getTablePlan(): Promise<TablePlan> {
  return invoke('get_table_plan')
}

/**
 * Managers only. `plan` is ranges with optional zone letters ("A 1-20, B 21-40"), `zoneNames` the
 * optional names of the zones ("A · Salle, B · Terrasse", empty for none). A table left out that
 * still has an open order stays on the Tables screen.
 */
export function setTablePlan(plan: string, zoneNames = ''): Promise<TablePlan> {
  return invoke('set_table_plan', { plan, zoneNames })
}

/** The covers (guests) set on an order (UX audit T5); null when none were set. */
export function getOrderCovers(orderId: number): Promise<number | null> {
  return invoke('get_order_covers', { orderId })
}

/** Set (1 to 30) or clear (null) the covers of an open table order; answers what is stored. */
export function setOrderCovers(orderId: number, covers: number | null): Promise<number | null> {
  return invoke('set_order_covers', { orderId, covers })
}

// ── B2B invoices (event I, M150) and Peppol ───────────────────

/** A saved B2B customer. */
export interface B2bCustomer {
  id: number
  vatNumber: string
  name: string
  street: string
  postalCode: string
  city: string
  countryCode: string
  /** `unknown`, `registered` or `not_registered`. */
  peppolStatus: PeppolStatus
  peppolCheckedAt: string | null
}

export type PeppolStatus = 'unknown' | 'registered' | 'not_registered'

/** The customer form; `id` set edits a known customer. */
export interface B2bCustomerInput {
  id: number | null
  vatNumber: string
  name: string
  street: string
  postalCode: string
  city: string
  /** ISO 3166-1 alpha-2; the country of the VAT number when empty. */
  countryCode: string
}

/** A signed sale that can go on an invoice. */
export interface InvoiceableSale {
  fiscalEventId: number
  ticketNumber: number
  posDateTime: string
  totalCents: number
  fdmId: string
  eventCounter: number
  totalCounter: number
  isRefund: boolean
  /** The number of the invoice that already covers this sale, or null. */
  invoicedBy: string | null
}

export interface InvoicePreviewLine {
  description: string
  /** Thousandths (2 pieces = 2000). */
  quantityMilli: number
  totalCents: number
  vatLabel: string
}

export interface InvoicePreviewVat {
  label: string
  /** Hundredths of a percent (21 % = 2100). */
  rateHundredths: number
  baseCents: number
  vatCents: number
  totalCents: number
}

/** What an invoice would contain; `problems` are coded errors that stop it. */
export interface InvoicePreview {
  sales: InvoiceableSale[]
  lines: InvoicePreviewLine[]
  vat: InvoicePreviewVat[]
  totalCents: number
  problems: string[]
}

/** The answer to a VAT number lookup (offline check, cached customer, Peppol). */
export interface CustomerLookup {
  vatNumber: string
  countryCode: string
  customer: B2bCustomer | null
  peppolStatus: PeppolStatus
  peppolChecked: boolean
  deliverable: boolean
  /** A Belgian customer on an installation without Peppol: the invoice will be refused. */
  peppolMissing?: boolean
}

export interface InvoiceResult {
  success: boolean
  fiscalEventId: number | null
  invoiceNo: string | null
  printed: boolean
  /** Printed, but the printer then said it stopped. */
  printerWarning?: string
  /** `queued` when a Peppol delivery was queued. */
  deliveryStatus: string | null
  error: string | null
}

export interface InvoiceSummary {
  id: number
  invoiceNo: string
  fiscalEventId: number
  issueDate: string
  customerName: string
  customerVatNumber: string
  totalCents: number
  saleEventIds: number[]
  /** `queued`, `accepted`, `failed`, or null (printed only). */
  deliveryStatus: string | null
  deliveryId: number | null
}

/** One Peppol delivery of the queue. */
export interface PeppolDelivery {
  id: number
  fiscalEventId: number | null
  invoiceNo: string
  customerEndpointId: string
  apVendor: string
  apMessageId: string | null
  /** `queued`, `accepted` or `failed` (parked). */
  status: string
  errorMsg: string | null
  attempts: number
  nextAttemptAt: string | null
  lastAttemptAt: string | null
  parkedAt: string | null
  acceptedAt: string | null
  createdAt: string
  lookupStatus: string
}

/** The Peppol panel: setup, queue counts and deliveries. */
export interface PeppolDeliveries {
  configured: boolean
  provider: string | null
  senderId: string | null
  queued: number
  accepted: number
  failed: number
  deliveries: PeppolDelivery[]
}

/** Recent signed sales a cashier can put on an invoice. */
export function listInvoiceableSales(limit?: number, query?: string): Promise<InvoiceableSale[]> {
  return invoke('list_invoiceable_sales', { limit, query })
}

/** What an invoice of these sales would contain, without signing. */
export function invoicePreview(saleEventIds: number[]): Promise<InvoicePreview> {
  return invoke('invoice_preview', { saleEventIds })
}

/** Checks a VAT number (offline) and asks Peppol about it (3 s at most). */
export function lookupB2bCustomer(vatNumber: string): Promise<CustomerLookup> {
  return invoke('lookup_b2b_customer', { vatNumber })
}

/** Known customers whose VAT number or name starts with `query`. */
export function searchB2bCustomers(query: string): Promise<B2bCustomer[]> {
  return invoke('search_b2b_customers', { query })
}

/** Creates or updates a customer. */
export function saveB2bCustomer(customer: B2bCustomerInput): Promise<B2bCustomer> {
  return invoke('save_b2b_customer', { customer })
}

/** M150: signs the invoice (event I) of the chosen sales for a saved customer, then prints it. */
export function signInvoiceFiscal(
  saleEventIds: number[],
  customerId: number,
  employeeInsz: string,
): Promise<InvoiceResult> {
  return invoke('sign_invoice_fiscal', { saleEventIds, customerId, employeeInsz })
}

/** The newest invoices, with the state of their Peppol delivery. */
export function listInvoices(limit?: number): Promise<InvoiceSummary[]> {
  return invoke('list_invoices', { limit })
}

/** Admins only. */
export function listPeppolDeliveries(limit?: number): Promise<PeppolDeliveries> {
  return invoke('list_peppol_deliveries', { limit })
}

/** Admins only: puts a parked delivery back in the queue. */
export function retryPeppolDelivery(deliveryId: number): Promise<void> {
  return invoke('retry_peppol_delivery', { deliveryId })
}

// Menu editor (managers; saves are refused while a catalog manages the menu, V11-D17).
/** Names per language code (`fr`, `nl`, `en`, `zh`, `de`). */
export type MenuNames = Record<string, string>

export interface AdminCategory {
  id: number
  names: MenuNames
  sort_order: number
  color: string | null
  active: boolean
}

export interface AdminProduct {
  id: number
  category_id: number
  names: MenuNames
  price_cents: number
  vat_code: string
  vat_code_takeaway: string | null
  kitchen_printer: boolean
  code: string | null
  open_price: boolean
  /** `price_cents` is then the price per kilo; the line comes from the scale. */
  sold_by_weight: boolean
  /** Weight of the empty container, sent to the scale with the price. */
  scale_tare_grams: number | null
  sort_order: number
  active: boolean
}

export interface AdminGroup {
  id: number
  menu_item_id: number
  names: MenuNames
  min_select: number
  max_select: number
  sort_order: number
  active: boolean
}

export interface AdminOption {
  id: number
  group_id: number
  names: MenuNames
  price_cents: number
  sort_order: number
  active: boolean
}

export interface MenuAdmin {
  /** Language codes a name can be given in; the first is required. */
  languages: string[]
  categories: AdminCategory[]
  products: AdminProduct[]
  groups: AdminGroup[]
  options: AdminOption[]
  /** Declared allergen lists of the products and options above; an entry with none has no information. */
  allergens: AdminAllergens[]
}

/** The declared allergen list of a product (`menu_item`) or an option (`modifier`) of the editor. */
export interface AdminAllergens {
  entity_type: 'menu_item' | 'modifier'
  entity_id: number
  contains: string[]
  may_contain: string[]
}

export interface MenuSaved {
  id: number
  menu: MenuAdmin
}

export interface MenuChange {
  id: number
  entity_type: 'category' | 'product' | 'modifier_group' | 'modifier'
  entity_id: number
  action: 'create' | 'update'
  label: string
  changed_fields: string[]
  before_json: string | null
  after_json: string
  changed_by: string
  changed_by_name: string
  changed_at: string
}

/** `base`: the entry as the form loaded it. The engine writes only the fields the form changed
 * from it, and refuses (`menu_changed_meanwhile`) a field that also changed since (a dashboard
 * edit pulled meanwhile). Absent for a new entry. */
export type SaveCategoryInput = Omit<AdminCategory, 'id'> & {
  id: number | null
  base?: AdminCategory | null
}
export type SaveProductInput = Omit<AdminProduct, 'id'> & {
  id: number | null
  base?: AdminProduct | null
}
export type SaveModifierGroupInput = Omit<AdminGroup, 'id'> & {
  id: number | null
  base?: AdminGroup | null
}
export type SaveModifierInput = Omit<AdminOption, 'id'> & {
  id: number | null
  base?: AdminOption | null
}

/** The whole menu with its names per language, hidden entries included. */
export function menuAdminGet(): Promise<MenuAdmin> {
  return invoke('menu_admin_get')
}

export function menuSaveCategory(input: SaveCategoryInput): Promise<MenuSaved> {
  return invoke('menu_save_category', { input })
}

export function menuSaveProduct(input: SaveProductInput): Promise<MenuSaved> {
  return invoke('menu_save_product', { input })
}

export function menuSaveModifierGroup(input: SaveModifierGroupInput): Promise<MenuSaved> {
  return invoke('menu_save_modifier_group', { input })
}

export function menuSaveModifier(input: SaveModifierInput): Promise<MenuSaved> {
  return invoke('menu_save_modifier', { input })
}

/** The change log of the menu, newest first. */
export function listMenuChanges(limit?: number): Promise<MenuChange[]> {
  return invoke('list_menu_changes', { limit })
}

// ── Owner alerts (Telegram messages to the owner's phone) ──────────

/** One switch per kind of alert. */
export interface AlertKinds {
  fdm: boolean
  printer: boolean
  terminal: boolean
  scale: boolean
  z_missing: boolean
  online_waiting: boolean
}

/** What the owner edits. */
export interface OwnerAlertsInput {
  enabled: boolean
  chat_id: string
  label: string
  language: 'fr' | 'zh' | 'en'
  kinds: AlertKinds
  z_deadline_hour: number
  online_wait_minutes: number
  reminder_minutes: number
}

/** The settings as stored, plus whether the bot token can be read (the token never leaves the engine). */
export interface OwnerAlerts extends Omit<OwnerAlertsInput, 'language'> {
  language: string
  token_configured: boolean
}

export interface AlertTestResult {
  sent: boolean
  detail: string
}

export interface AlertLogRow {
  id: number
  kind: string
  transition: string
  detail: string | null
  outcome: string
  http_status: number | null
  created_at: string
}

export function getOwnerAlerts(): Promise<OwnerAlerts> {
  return invoke('get_owner_alerts')
}

/** Managers only. Logged. */
export function setOwnerAlerts(input: OwnerAlertsInput): Promise<OwnerAlerts> {
  return invoke('set_owner_alerts', { input })
}

/** Managers only. Sends one message now; refuses with `alerts_send_failed|detail=...`. */
export function sendTestAlert(): Promise<AlertTestResult> {
  return invoke('send_test_alert')
}

/** Managers only. Newest first. */
export function listOwnerAlertLog(limit: number): Promise<AlertLogRow[]> {
  return invoke('list_owner_alert_log', { limit })
}

// ── The 14 EU allergens ────────────────────────────────────────────

/** One of the 14 allergens of Annex II, with its name per language. */
export interface AllergenEntry {
  code: string
  /** Annex II number, 1 to 14. */
  number: number
  names: { fr: string; nl: string; en: string; zh: string }
}

/** An allergen on a sheet, named in the sheet's language. */
export interface AllergenRef {
  code: string
  number: number
  name: string
}

export interface AllergenSheetOption {
  group: string
  name: string
  declared: boolean
  contains: AllergenRef[]
  traces: AllergenRef[]
}

export interface AllergenSheetProduct {
  id: number
  name: string
  name_fr: string
  /** False: no information (never "no allergen"). */
  declared: boolean
  contains: AllergenRef[]
  traces: AllergenRef[]
  options: AllergenSheetOption[]
}

export interface AllergenSheet {
  lang: string
  products: AllergenSheetProduct[]
}

/** The 14 allergens in Annex order, for the legend. */
export function listAllergens(): Promise<AllergenEntry[]> {
  return invoke('list_allergens')
}

/** The sheet of one product, or of the whole active menu (`null`). */
export function getAllergenSheet(menuItemId: number | null, lang?: string): Promise<AllergenSheet> {
  return invoke('get_allergen_sheet', { menuItemId, lang })
}

/** Prints the sheet (fr, nl, en or de); a printer failure is the outcome, not an error. */
export function printAllergenSheet(menuItemId: number | null, lang?: string): Promise<SlipOutcome> {
  return invoke('print_allergen_sheet', { menuItemId, lang })
}

/** The edit of one list; `declared: false` puts the entry back to "no information". */
export interface SetAllergensInput {
  entity_type: 'menu_item' | 'modifier'
  entity_id: number
  declared: boolean
  contains: string[]
  may_contain: string[]
}

/** Managers only; refused while a catalog manages the menu. Answers whether anything changed. */
export function setAllergens(input: SetAllergensInput): Promise<boolean> {
  return invoke('set_allergens', { input })
}

// ── Quick notes (the chips of the kitchen note dialog, local data) ──

/** The quick notes of this installation, in display order. */
export interface QuickNotes {
  notes: string[]
}

/** Any logged-in operator; a new installation reads the nine usual notes. */
export function getQuickNotes(): Promise<QuickNotes> {
  return invoke('get_quick_notes')
}

/** Managers only. Each chip is a valid kitchen note (60 printable characters), at most 24. */
export function setQuickNotes(input: QuickNotes): Promise<QuickNotes> {
  return invoke('set_quick_notes', { input })
}

// ── Bar / kitchen printers (local data) ────────────────────────────

/** What a printer's slips are written in: the ticket language, Chinese, or both. */
export type SlipLanguage = 'ticket' | 'chinese' | 'both'

export interface SlipPrinter {
  id: number
  name: string
  /** `host` or `host:port`. */
  address: string
  paperMm: 80 | 58
  language: SlipLanguage
}

/** A category or a product and the printer it goes to. */
export interface SlipRoute {
  id: number
  printerId: number
}

/** Empty: the single printer of the installation. The first printer takes what no route names. */
export interface SlipPrinters {
  printers: SlipPrinter[]
  categories: SlipRoute[]
  /** Products that do not follow their category. */
  products: SlipRoute[]
}

/** A bar / kitchen slip that did not come out. */
export interface FailedSlip {
  id: number
  /** Empty with a single slip printer. */
  printerName: string
  /** The table or the takeaway number; empty for a direct sale. */
  label: string
  time: string
}

/** Any logged-in operator. */
export function getSlipPrinters(): Promise<SlipPrinters> {
  return invoke('get_slip_printers')
}

/** Managers only. */
export function setSlipPrinters(input: SlipPrinters): Promise<SlipPrinters> {
  return invoke('set_slip_printers', { input })
}

/** Whether each printer of the stored list answers. */
export function checkSlipPrinters(): Promise<{ id: number; name: string; connected: boolean }[]> {
  return invoke('check_slip_printers')
}

export function listFailedSlips(): Promise<FailedSlip[]> {
  return invoke('list_failed_slips')
}

/** Prints under a "reprint" heading; `nothing_to_print` when someone else already did. */
export function reprintFailedSlip(id: number): Promise<SlipOutcome> {
  return invoke('reprint_failed_slip', { id })
}

export function dismissFailedSlip(id: number): Promise<void> {
  return invoke('dismiss_failed_slip', { id })
}

// ── Favourites tab (UX audit C12, local data) ──────────────────────

/** Where the "Favoris" tab takes its products from. */
export type FavouritesMode = 'top_sold' | 'selection'

/** The favourites setting: the mode and the manager's selection (product ids, in the order they were added). */
export interface FavouritesSettings {
  mode: FavouritesMode
  selection: number[]
}

/** Any logged-in operator; a new installation reads `top_sold` and no selection. */
export function getFavouritesSettings(): Promise<FavouritesSettings> {
  return invoke('get_favourites_settings')
}

/** Managers only. A product the menu does not know is refused, at most 30 products. */
export function setFavouritesSettings(input: FavouritesSettings): Promise<FavouritesSettings> {
  return invoke('set_favourites_settings', { input })
}

/** Managers only: star (appended to the selection) or unstar one product. */
export function setFavourite(menuItemId: number, favourite: boolean): Promise<FavouritesSettings> {
  return invoke('set_favourite', { menuItemId, favourite })
}

/** The products of the "Favoris" tab, names in `lang`; empty when there is nothing to show. */
export function listFavourites(lang?: string): Promise<MenuItem[]> {
  return invoke('list_favourites', { lang })
}

// ── Numbered takeaway (UX audit T2, local data) ────────────────────

/** The number of the day and the customer of a takeaway order. */
export interface TakeawayTag {
  orderId: number
  /** The business day the number belongs to (`YYYY-MM-DD`). */
  day: string
  number: number
  /** `E-61`. */
  label: string
  customerName: string | null
  customerPhone: string | null
  /** The order goes to the kitchen before it is paid ("payer au retrait"). */
  payOnCollection: boolean
  /** When the customer comes (`HH:MM`), if the operator typed it. */
  pickupTime: string | null
}

/** The first takeaway number of each day (1 to 999, 61 by default). */
export interface TakeawayNumbering {
  firstNumber: number
}

/** Any logged-in operator. */
export function getTakeawayNumbering(): Promise<TakeawayNumbering> {
  return invoke('get_takeaway_numbering')
}

/** Managers only. Applies to the next number handed out. */
export function setTakeawayNumbering(input: TakeawayNumbering): Promise<TakeawayNumbering> {
  return invoke('set_takeaway_numbering', { input })
}

/** The tag of an order; null for a table, an online order or a takeaway that predates the numbering. */
export function getTakeawayTag(orderId: number): Promise<TakeawayTag | null> {
  return invoke('get_takeaway_tag', { orderId })
}

/** Set (null or empty clears) the name and the phone of the customer of an open takeaway. Both are replaced. */
export function setTakeawayCustomer(
  orderId: number,
  name: string | null,
  phone: string | null,
): Promise<TakeawayTag> {
  return invoke('set_takeaway_customer', { orderId, name, phone })
}

/** Make an open takeaway paid on collection, with its pickup time if known, or a direct sale again. */
export function setTakeawayPickup(
  orderId: number,
  payOnCollection: boolean,
  pickupTime: string | null,
): Promise<TakeawayTag> {
  return invoke('set_takeaway_pickup', { orderId, payOnCollection, pickupTime })
}

// ── Multi-purpose gift vouchers ─────────────────────────────

export interface GiftVoucherSettings {
  enabled: boolean
  /** 12 to 36. */
  validity_months: number
  /** Largest voucher sold, in cents. */
  max_amount_cents: number
}

export interface GiftVoucherMovement {
  /** `issue`, `redeem` or `cancel`. */
  kind: 'issue' | 'redeem' | 'cancel'
  amount_cents: number
  date: string
  /** The ticket that made it (`N 1234`). */
  ticket: string
}

export interface GiftVoucherView {
  id: number
  /** The code is masked: it is printed in full on the voucher only. */
  code_masked: string
  face_value_cents: number
  balance_cents: number
  issued_on: string
  expires_on: string
  status: 'active' | 'used' | 'expired' | 'cancelled'
  training: boolean
  movements: GiftVoucherMovement[]
}

export function getGiftVoucherSettings(): Promise<GiftVoucherSettings> {
  return invoke('get_gift_voucher_settings')
}

export function setGiftVoucherSettings(input: GiftVoucherSettings): Promise<GiftVoucherSettings> {
  return invoke('set_gift_voucher_settings', { input })
}

/** Sells a voucher: a fixed-quantity line of the system product. */
export function addGiftVoucherLine(orderId: number, amountCents: number): Promise<OrderLine> {
  return invoke('add_gift_voucher_line', { orderId, amountCents })
}

/** Finds a voucher by its 12-digit code (5 failures a minute, then a wait). */
export function lookupGiftVoucher(code: string): Promise<GiftVoucherView> {
  return invoke('lookup_gift_voucher', { code })
}

/** Managers only; `status` filters on active, used, expired or cancelled. */
export function listGiftVouchers(status?: string): Promise<GiftVoucherView[]> {
  return invoke('list_gift_vouchers', { status: status ?? null })
}

/** Prints a voucher again, marked DUPLICATA (managers only). */
export function printGiftVoucher(voucherId: number): Promise<SlipOutcome> {
  return invoke('print_gift_voucher', { voucherId })
}

// The checkout scale (crates/pos-engine/src/commands/scale.rs)
export interface ScaleStatus {
  configured: boolean
  connected: boolean
  busy: boolean
  /** Last verdict of its software check: ok, refused, no_values, unknown. */
  check: string
}

export function getScaleStatus(): Promise<ScaleStatus> {
  return invoke('get_scale_status')
}

/** Weighs the product and adds the line; resolves once the load is stable. */
/** Weigh a product sold by weight; `modifierIds` are the options picked first (a bowl's broth). */
export function scaleStartWeighing(
  orderId: number,
  menuItemId: number,
  modifierIds: number[] = [],
): Promise<OrderLine> {
  return invoke('scale_start_weighing', {
    input: { order_id: orderId, menu_item_id: menuItemId, modifier_ids: modifierIds },
  })
}

export function scaleCancelWeighing(): Promise<void> {
  return invoke('scale_cancel_weighing')
}
