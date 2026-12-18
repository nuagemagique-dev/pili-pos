import { describe, expect, it } from 'vite-plus/test'
import type { RefundPreview } from '../api/ipc'
import type { OrderLine } from '../types'
import { netTotalCents } from './cartAmounts'
import {
  adjustQuantity,
  recapLines,
  refundItems,
  remainingQuantity,
  toggleLine,
} from './refundSelection'

function line(id: number, quantity: number, unit: number): OrderLine {
  return {
    id,
    order_id: 1,
    menu_item_id: 100 + id,
    quantity,
    unit_price_cents: unit,
    vat_code: 'A',
    name: `P${id}`,
    modifiers_json: null,
    created_at: '2026-12-17T10:00:00Z',
    department_id: '1',
    department_name: 'D',
  } as OrderLine
}

// A sale of 3 sake (one already refunded) and 1 maki, 10 % off.
const preview: RefundPreview = {
  lines: [
    { lineId: 1, menuItemId: 101, soldQuantity: 3, remainingQuantity: 2 },
    { lineId: 2, menuItemId: 102, soldQuantity: 1, remainingQuantity: 0 },
  ],
  items: [{ lineId: 1, quantity: 2, grossCents: 1300, discountCents: -130 }],
  totalCents: -1170,
  roundingCents: 0,
  cashOutCents: 1170,
  error: null,
}

describe('remainingQuantity', () => {
  it('is what the engine says is left, 0 while unknown', () => {
    expect(remainingQuantity(preview, 1)).toBe(2)
    expect(remainingQuantity(preview, 2)).toBe(0)
    expect(remainingQuantity(preview, 9)).toBe(0)
    expect(remainingQuantity(null, 1)).toBe(0)
  })
})

describe('toggleLine', () => {
  it('ticks what is left, not what was sold', () => {
    expect(toggleLine(new Map(), 1, 2).get(1)).toBe(2)
  })
  it('never ticks a line with nothing left', () => {
    expect(toggleLine(new Map(), 2, 0).has(2)).toBe(false)
  })
  it('unticks a ticked line', () => {
    expect(toggleLine(new Map([[1, 2]]), 1, 2).has(1)).toBe(false)
  })
})

describe('adjustQuantity', () => {
  it('stays between 1 and what is left', () => {
    const checked = new Map([[1, 2]])
    expect(adjustQuantity(checked, { lineId: 1, remaining: 2 }, 1).get(1)).toBe(2)
    expect(adjustQuantity(checked, { lineId: 1, remaining: 2 }, -5).get(1)).toBe(1)
  })
  it('leaves an unticked line alone', () => {
    expect(adjustQuantity(new Map(), { lineId: 1, remaining: 2 }, 1).has(1)).toBe(false)
  })
})

describe('refundItems and recapLines', () => {
  const lines = [line(1, 3, 650), line(2, 1, 1200)]
  it('sends the ticked lines with their line id', () => {
    expect(refundItems(new Map([[1, 2]]), lines)).toEqual([
      { menuItemId: 101, quantity: 2, lineId: 1 },
    ])
  })
  it('carries the discount the engine gives back, so the recap adds up to its total', () => {
    const recap = recapLines(new Map([[1, 2]]), lines, preview)
    expect(recap).toHaveLength(1)
    expect(recap[0]).toMatchObject({ id: 1, quantity: 2, discount_cents: -130 })
    expect(netTotalCents(recap)).toBe(-preview.totalCents)
  })
})
