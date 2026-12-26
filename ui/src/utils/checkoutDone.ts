import type { CheckoutResult } from '../types'

/** How long the done screen stays before it returns to the tables by itself. */
export const DONE_AUTO_RETURN_MS = 2000

/**
 * Whether the done screen has something the operator must decide or
 * read, so it must not leave by itself: the paper ticket was not
 * printed or the printer stopped on it, the digital ticket waits in the outbox, or a gift voucher
 * slip has a note. (A sale is never a success without the FDM: there is
 * no unsigned ticket to warn about.)
 * Anything else (OK, the change) is read in two seconds and the screen
 * returns to the tables.
 */
export function doneNeedsAttention(result: CheckoutResult | null): boolean {
  if (!result) return false
  if (result.delivery?.needsPaper === true) return true
  if (result.delivery?.printerWarning !== undefined) return true
  if (result.delivery?.email === 'queued') return true
  return (result.gift_voucher_prints ?? []).length > 0
}
