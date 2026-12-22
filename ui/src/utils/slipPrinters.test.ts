import { describe, expect, it } from 'vite-plus/test'
import type { SlipPrinters } from '../api/ipc'
import {
  addPrinter,
  categoryPrinter,
  nextLanguage,
  printerAddressOk,
  printerNameOk,
  removePrinter,
  routeOf,
  withRoute,
} from './slipPrinters'

const list: SlipPrinters = {
  printers: [
    { id: 1, name: 'Bar', address: '10.0.0.1', paperMm: 80, language: 'ticket' },
    { id: 2, name: 'Sushi', address: '10.0.0.2', paperMm: 58, language: 'both' },
  ],
  categories: [{ id: 5, printerId: 2 }],
  products: [{ id: 70, printerId: 2 }],
}

describe('the slip printers draft', () => {
  it('refuses a blank, long or repeated name', () => {
    expect(printerNameOk(list, 'Cuisine')).toBe(true)
    expect(printerNameOk(list, ' ')).toBe(false)
    expect(printerNameOk(list, 'x'.repeat(25))).toBe(false)
    expect(printerNameOk(list, 'bar')).toBe(false)
    expect(printerNameOk(list, 'bar', 1)).toBe(true)
  })

  it('takes a host with or without a port', () => {
    expect(printerAddressOk('192.168.1.50')).toBe(true)
    expect(printerAddressOk('192.168.1.50:9100')).toBe(true)
    expect(printerAddressOk('192.168.1.50 9100')).toBe(false)
    expect(printerAddressOk('192.168.1.50:')).toBe(false)
    expect(printerAddressOk('')).toBe(false)
  })

  it('adds a printer with a new id', () => {
    expect(addPrinter(list, ' Chaud ', '10.0.0.3').printers.at(-1)).toEqual({
      id: 3,
      name: 'Chaud',
      address: '10.0.0.3',
      paperMm: 80,
      language: 'both',
    })
  })

  it('goes through the three languages', () => {
    expect(nextLanguage('both')).toBe('chinese')
    expect(nextLanguage('chinese')).toBe('ticket')
    expect(nextLanguage('ticket')).toBe('both')
  })

  it('removes a printer with its routes', () => {
    expect(removePrinter(list, 2)).toEqual({
      printers: [list.printers[0]],
      categories: [],
      products: [],
    })
  })

  it('routes a category, else the first printer takes it', () => {
    expect(categoryPrinter(list, 5)).toBe(2)
    expect(categoryPrinter(list, 6)).toBe(1)
    expect(withRoute(list.categories, 5, 1)).toEqual([{ id: 5, printerId: 1 }])
    expect(withRoute(list.categories, 5, null)).toEqual([])
    expect(routeOf(list.products, 71)).toBeNull()
  })
})
