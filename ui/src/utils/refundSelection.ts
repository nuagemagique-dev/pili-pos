// The refund dialog's selection: which lines of the sale, how many of each.
// What can still go back and what the refund pays out come from the engine
// (`refund_preview`); this file only keeps the ticked quantities inside them.

import type { RefundItem, RefundPreview } from '../api/ipc'
import type { OrderLine } from '../types'

/** What is left to refund of a line, as the engine counts it (0 while unknown). */
export function remainingQuantity(preview: RefundPreview | null, lineId: number): number {
  return preview?.lines.find((l) => l.lineId === lineId)?.remainingQuantity ?? 0
}

/** Tick a line with all that is left of it, or untick it. A line with nothing left stays unticked. */
export function toggleLine(
  checked: Map<number, number>,
  lineId: number,
  remaining: number,
): Map<number, number> {
  const map = new Map(checked)
  if (map.has(lineId)) {
    map.delete(lineId)
  } else if (remaining > 0) {
    map.set(lineId, remaining)
  }
  return map
}

/** Change a ticked quantity, kept between 1 and what is left of the line. */
export function adjustQuantity(
  checked: Map<number, number>,
  line: { lineId: number; remaining: number },
  delta: number,
): Map<number, number> {
  const map = new Map(checked)
  const current = map.get(line.lineId)
  if (current === undefined || line.remaining < 1) return map
  map.set(line.lineId, Math.max(1, Math.min(line.remaining, current + delta)))
  return map
}

/** The refund request of the ticked lines, in the order of the sale. */
export function refundItems(checked: Map<number, number>, lines: OrderLine[]): RefundItem[] {
  return lines
    .filter((l) => checked.has(l.id))
    .map((l) => ({ menuItemId: l.menu_item_id, quantity: checked.get(l.id)!, lineId: l.id }))
}

/**
 * The ticked lines with their ticked quantity and the discount the engine gives
 * back with them (`discount_cents`, negative), for the recap and its VAT summary.
 */
export function recapLines(
  checked: Map<number, number>,
  lines: OrderLine[],
  preview: RefundPreview | null,
): (OrderLine & { discount_cents: number })[] {
  return lines
    .filter((l) => checked.has(l.id))
    .map((l) => ({
      ...l,
      quantity: checked.get(l.id)!,
      discount_cents: preview?.items.find((i) => i.lineId === l.id)?.discountCents ?? 0,
    }))
}
