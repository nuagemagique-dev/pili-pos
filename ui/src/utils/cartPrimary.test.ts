import { describe, expect, it } from 'vite-plus/test'
import { kitchenIsPrimary, sendableLineCount, type SendableLine } from './cartPrimary'

function line(change: Partial<SendableLine> = {}): SendableLine {
  return {
    unsent_quantity: 0,
    bowl_line_id: null,
    ...change,
  }
}

describe('sendableLineCount', () => {
  it('counts the lines with something unsent', () => {
    const lines = [line({ unsent_quantity: 2 }), line({ unsent_quantity: 1 }), line()]
    expect(sendableLineCount(lines, true)).toBe(2)
  })

  it('does not count a bowl option as a line of its own', () => {
    const lines = [line({ unsent_quantity: 1 }), line({ unsent_quantity: 1, bowl_line_id: 1 })]
    expect(sendableLineCount(lines, true)).toBe(1)
  })

  it('is zero for a takeaway, whose lines go out with the sale', () => {
    const lines = [line({ unsent_quantity: 2 })]
    expect(sendableLineCount(lines, false)).toBe(0)
  })
})

describe('kitchenIsPrimary', () => {
  it('is the primary while lines wait to be sent', () => {
    expect(kitchenIsPrimary({ kitchenFirst: true, canTakePayment: true, sendableLines: 2 })).toBe(
      true,
    )
  })

  it('gives the primary back to PAYER once everything is sent', () => {
    expect(kitchenIsPrimary({ kitchenFirst: true, canTakePayment: true, sendableLines: 0 })).toBe(
      false,
    )
  })

  it('is always the primary for a role that cannot pay', () => {
    expect(kitchenIsPrimary({ kitchenFirst: true, canTakePayment: false, sendableLines: 0 })).toBe(
      true,
    )
  })

  it('never applies to a takeaway', () => {
    expect(kitchenIsPrimary({ kitchenFirst: false, canTakePayment: false, sendableLines: 0 })).toBe(
      false,
    )
  })
})
