import { defineStore } from 'pinia'
import { listen } from '@tauri-apps/api/event'
import {
  hubriseListWebshopOrders,
  hubrisePatchOrderStatus,
  hubriseSetConfirmedTime,
  pullOnlineOrders,
  printWebshopCustomer,
  printWebshopKitchen,
  webshopAcceptOrder,
  webshopCloseCancelledOrder,
  webshopCompleteOrder,
  webshopHandoverOrder,
  webshopRefundOrder,
  webshopRejectOrder,
  type WebshopOrderSummary,
} from '../api/ipc'
import { useI18n } from '../i18n'
import { useToastStore } from './toast'
import { useEftStore } from './eft'
import type { CheckoutResult, CheckoutPaymentMethod } from '../types'
import { describeError, errorCode } from '../utils/errorMessages'
import { lateCount as countLate } from '../utils/webshopLate'
import type { RejectReason } from '../utils/webshopRights'
import { terminalCollectStep } from '../utils/webshopCollect'
import { formatPrice } from '../utils/format'

/** How often the clock of the late orders moves (milliseconds). */
export const LATE_CLOCK_TICK_MS = 5000

/**
 * True when the restaurant's own driver takes the order: every delivery
 * of the own webshop, and a platform's (Deliveroo / Uber Eats / Takeaway)
 * when it carries an address, which platforms only send for the orders
 * the restaurant delivers itself.
 */
export function restaurantDelivers(order: WebshopOrderSummary): boolean {
  if (order.service_type !== 'delivery') return false
  const isOwnWebshop = (order.source?.toLowerCase() ?? '').includes('web')
  const address = [
    order.customer_address_1,
    order.customer_address_2,
    order.customer_postal_code,
    order.customer_city,
  ]
  return isOwnWebshop || address.some((part) => (part ?? '').trim() !== '')
}

/**
 * Default preparation window in minutes, applied automatically on
 * Accepter. A delivery by the restaurant's own driver gets a longer
 * default because the driver covers the transit. A platform's rider
 * and collection orders use the base prep window.
 */
function defaultPrepMinutes(order: WebshopOrderSummary): number {
  return restaurantDelivers(order) ? 40 : 30
}

interface WebshopOrdersState {
  orders: WebshopOrderSummary[]
  loading: boolean
  error: string | null
  listenersAttached: boolean
  /** The time the waiting of the new orders is counted to (UX audit O3); moves while the board is followed. */
  now: number
}

// Pure: with HubRise off nothing calls it, and the certification
// bundle drops the store and its webshop commands.
export const useWebshopOrdersStore = /* #__PURE__ */ defineStore('webshopOrders', {
  state: (): WebshopOrdersState => ({
    orders: [],
    loading: false,
    error: null,
    listenersAttached: false,
    now: Date.now(),
  }),

  getters: {
    // Orders still waiting for an operator decision (accept/reject).
    // Local `status === 'open'` is not a useful signal here - every
    // ingested webshop row starts as 'open', so including it would
    // count accepted/in-prep orders too.
    // Signed orders HubRise cancelled wait for staff too (refund or
    // closing).
    pendingCount(state): number {
      return state.orders.filter((o) => {
        const fiscal = o.webshop?.fiscal_state ?? 'pending'
        if (fiscal === 'refund_pending' || fiscal === 'cancel_pending') return true
        return (
          fiscal === 'pending' && (o.hubrise_status === 'new' || o.hubrise_status === 'received')
        )
      }).length
    },
    inProgressCount(state): number {
      return state.orders.filter(
        (o) => o.hubrise_status === 'accepted' || o.hubrise_status === 'in_preparation',
      ).length
    },
    /** Orders nobody answered for 5 minutes: the banner of every staff screen and the repeated chime. */
    lateCount(state): number {
      return countLate(state.orders, state.now)
    },
    readyCount(state): number {
      return state.orders.filter((o) => o.hubrise_status === 'awaiting_collection').length
    },
  },

  actions: {
    async fetchOrders() {
      this.now = Date.now()
      this.loading = true
      this.error = null
      try {
        this.orders = await hubriseListWebshopOrders()
      } catch (err) {
        this.error = describeError(err)
      } finally {
        this.loading = false
      }
    },

    async patchStatus(hubriseOrderId: string, newStatus: string) {
      try {
        await hubrisePatchOrderStatus(hubriseOrderId, newStatus)
        // Optimistic update; the poller will eventually reconcile.
        const target = this.orders.find((o) => o.hubrise_order_id === hubriseOrderId)
        if (target) {
          target.hubrise_status = newStatus
        }
      } catch (err) {
        this.error = describeError(err)
        throw err
      }
    },

    /**
     * Accepter: the backend signs the order (N if prepaid, P if
     * unpaid) and tells HubRise `accepted` with the target time: the
     * restaurant default unless HubRise already set one.
     */
    async acceptOrder(order: WebshopOrderSummary) {
      const minutes = defaultPrepMinutes(order)
      const confirmed =
        order.confirmed_time ?? new Date(Date.now() + minutes * 60_000).toISOString()
      await this.run(async () => {
        const result = await webshopAcceptOrder(order.id, confirmed)
        if (!result.kitchen_printed) this.warnKitchen()
      })
    },

    /** Refuser: the chosen reason goes to pili-api as its code
     * (`out_of_stock`, `too_busy`, `closed`); "other" sends none. */
    async rejectOrder(order: WebshopOrderSummary, reason?: RejectReason) {
      const sent = reason && reason !== 'other' ? reason : undefined
      await this.run(() => webshopRejectOrder(order.id, sent))
    },

    /** Encaisser an unpaid order, cash or card for its total. */
    async collectOrder(order: WebshopOrderSummary, method: CheckoutPaymentMethod) {
      // A linked terminal charges the card first (same overlay as the
      // checkout); the handover then carries the approved payment.
      if (method === 'card' && useEftStore().active) {
        await this.collectOnTerminal(order)
        return
      }
      const payments =
        method === 'cash' ? [{ method }] : [{ method, amount_cents: order.total_cents }]
      await this.runSale(() => webshopHandoverOrder(order.id, payments))
    },

    /**
     * Encaisser carte on the linked terminal. Recovery first: a payment
     * of the order still waiting for its answer is checked, an approved
     * unused one is used as is (it must be: a charged card is never
     * forgotten). Only what is left is asked of the terminal. Declined,
     * cancelled or unanswered: nothing is signed, the operator may try
     * again.
     */
    async collectOnTerminal(order: WebshopOrderSummary) {
      const eft = useEftStore()
      try {
        await eft.load(order.id)
        for (const waiting of [...eft.open]) {
          if (!(await eft.verify(waiting))) return
        }
        const paid = eft.approved.reduce((sum, p) => sum + p.amount_cents, 0)
        const step = terminalCollectStep(paid, order.total_cents)
        if (step.kind === 'overpaid') {
          // The sale must use every approved payment, exactly: the engine
          // would refuse it. Say why, sign nothing.
          const { t } = useI18n()
          useToastStore().show(
            t('webshop_eft_overpaid', {
              paid: formatPrice(step.paidCents),
              total: formatPrice(step.totalCents),
            }),
            'error',
            8000,
          )
          return
        }
        if (step.kind === 'charge' && !(await eft.charge(order.id, step.cents))) return
        const payments = eft.approved.map((p) => ({
          method: 'card' as const,
          amount_cents: p.amount_cents,
          eft_payment_id: p.id,
        }))
        await this.runSale(() => webshopHandoverOrder(order.id, payments))
      } finally {
        eft.clear()
      }
    },

    /** A prepaid order leaves: its sale is already signed. */
    async completeOrder(order: WebshopOrderSummary) {
      await this.run(() => webshopCompleteOrder(order.id))
    },

    /** Rembourser: the logged-in manager confirms the refund. */
    async refundOrder(order: WebshopOrderSummary, managerInsz: string) {
      await this.runSale(() => webshopRefundOrder(order.id, managerInsz))
    },

    /** Clôturer an unpaid order cancelled after its P. */
    async closeCancelledOrder(order: WebshopOrderSummary) {
      await this.runSale(() => webshopCloseCancelledOrder(order.id))
    },

    /** Actualiser: pull the online orders from pili-api now. */
    async resync() {
      await this.run(() => pullOnlineOrders())
    },

    /** Run a board action, show its error, reload the board. */
    async run(action: () => Promise<unknown>) {
      const toast = useToastStore()
      try {
        await action()
      } catch (err) {
        toast.show(describeError(err), 'error')
        throw err
      } finally {
        await this.fetchOrders()
      }
    },

    /** [`run`] for an action that signs a sale and answers with it. */
    async runSale(action: () => Promise<CheckoutResult>) {
      await this.run(async () => {
        const result = await action()
        if (!result.success) throw new Error(result.error ?? 'internal')
      })
    },

    warnKitchen() {
      const toast = useToastStore()
      const { t } = useI18n()
      toast.show(t('webshop_toast_printer_missing'), 'warning')
    },

    async startPreparation(hubriseOrderId: string) {
      await this.patchStatus(hubriseOrderId, 'in_preparation')
    },
    async markReady(hubriseOrderId: string) {
      await this.patchStatus(hubriseOrderId, 'awaiting_collection')
    },
    async markOutForDelivery(hubriseOrderId: string) {
      await this.patchStatus(hubriseOrderId, 'in_delivery')
    },

    /**
     * Push the HubRise `confirmed_time` forward by `minutes`. The
     * increment stacks on top of the current `confirmed_time` (so
     * tapping +15 twice moves the target by 30 min) and clamps the
     * base to "now" when the existing time is already in the past,
     * so a stale target can never be reinforced.
     */
    async delayByMinutes(hubriseOrderId: string, minutes: number) {
      const toast = useToastStore()
      const { t } = useI18n()
      const target = this.orders.find((o) => o.hubrise_order_id === hubriseOrderId)
      const now = Date.now()
      const confirmed = target?.confirmed_time ?? ''
      const currentMs = confirmed === '' ? now : new Date(confirmed).getTime()
      const baseMs = Number.isFinite(currentMs) ? Math.max(currentMs, now) : now
      const iso = new Date(baseMs + minutes * 60_000).toISOString()
      try {
        await hubriseSetConfirmedTime(hubriseOrderId, iso)
        if (target) target.confirmed_time = iso
        toast.show(`${t('webshop_toast_delay_ok')} +${minutes} min`, 'success')
      } catch (err) {
        toast.show(describeError(err), 'error')
        throw err
      }
    },

    async printKitchen(orderId: number) {
      const toast = useToastStore()
      const { t } = useI18n()
      try {
        await printWebshopKitchen(orderId)
        toast.show(t('webshop_toast_print_ok'), 'success')
      } catch (err) {
        if (errorCode(err) === 'printer_not_configured') {
          toast.show(t('webshop_toast_printer_missing'), 'warning')
        } else {
          toast.show(describeError(err), 'error')
        }
      }
    },

    async printCustomer(orderId: number) {
      const toast = useToastStore()
      const { t } = useI18n()
      try {
        await printWebshopCustomer(orderId)
        toast.show(t('webshop_toast_print_ok'), 'success')
      } catch (err) {
        if (errorCode(err) === 'printer_not_configured') {
          toast.show(t('webshop_toast_printer_missing'), 'warning')
        } else {
          toast.show(describeError(err), 'error')
        }
      }
    },

    async attachListeners() {
      if (this.listenersAttached) return
      this.listenersAttached = true
      // The age of the new orders moves on its own: the late banner and the repeated chime follow it.
      setInterval(() => {
        this.now = Date.now()
      }, LATE_CLOCK_TICK_MS)

      await listen('webshop-order-received', () => {
        void this.fetchOrders()
      })
      await listen('webshop-order-updated', () => {
        void this.fetchOrders()
      })
    },
  },
})
