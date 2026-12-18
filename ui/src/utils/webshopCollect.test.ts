import { describe, expect, it } from 'vite-plus/test'
import { terminalCollectStep } from './webshopCollect'

describe('terminalCollectStep', () => {
  it('charges what is left', () => {
    expect(terminalCollectStep(0, 2450)).toEqual({ kind: 'charge', cents: 2450 })
    expect(terminalCollectStep(1000, 2450)).toEqual({ kind: 'charge', cents: 1450 })
  })
  it('hands over when the approved payments are the total', () => {
    expect(terminalCollectStep(2450, 2450)).toEqual({ kind: 'handover' })
  })
  it('says so when more was approved than the order costs', () => {
    expect(terminalCollectStep(3000, 2450)).toEqual({
      kind: 'overpaid',
      paidCents: 3000,
      totalCents: 2450,
    })
  })
})
