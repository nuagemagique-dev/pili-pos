// The amounts the screen computes before the engine signs them, on the
// cases crates/pos-engine/tests/ui_amount_cases.rs checks against the
// engine (fixtures/amountCases.json): both sides read the same file.
import { describe, expect, it } from 'vite-plus/test'
import { discountPreviewCents } from './cartAmounts'
import { cashDueCents } from './dishSplit'
import { round5 } from './format'
import cases from './fixtures/amountCases.json'

describe('amounts shared with the engine', () => {
  it('rounds cash like the signed ticket', () => {
    expect(cases.cashRounding.length).toBeGreaterThan(0)
    for (const c of cases.cashRounding) expect(round5(c.cents), JSON.stringify(c)).toBe(c.rounded)
  })

  it('previews a percent discount like the engine applies it', () => {
    expect(cases.percentDiscount.length).toBeGreaterThan(0)
    for (const c of cases.percentDiscount)
      expect(discountPreviewCents('percent', c.percent, c.net), JSON.stringify(c)).toBe(c.discount)
  })

  it('splits the cash due so the parts add up to the rounded cash line', () => {
    for (const c of cases.cashRounding.filter((x) => x.cents > 0)) {
      const first = Math.floor(c.cents / 3)
      const dues = [cashDueCents(0, first), cashDueCents(first, c.cents - first)]
      expect(dues[0] + dues[1], JSON.stringify(c)).toBe(c.rounded)
    }
  })
})
