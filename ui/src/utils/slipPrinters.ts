// The bar / kitchen printers of Settings: the pure rules of the draft. The engine checks the list
// again (`slip_printers_invalid`). Same rules as `SlipPrintersDraft.kt` on Android.
import type { SlipLanguage, SlipPrinter, SlipPrinters, SlipRoute } from '../api/ipc'

export const SLIP_PRINTERS_MAX = 8
export const PRINTER_NAME_MAX = 24
export const PRINTER_ADDRESS_MAX = 60

/** The name fits and no other printer (but `selfId`) has it. */
export function printerNameOk(list: SlipPrinters, name: string, selfId?: number): boolean {
  const wanted = name.trim().toLowerCase()
  if (wanted === '' || name.trim().length > PRINTER_NAME_MAX) return false
  return !list.printers.some((p) => p.id !== selfId && p.name.toLowerCase() === wanted)
}

/** `host` or `host:port`, no space. */
export function printerAddressOk(address: string): boolean {
  return /^[^\s:]+(?::\d{1,5})?$/u.test(address.trim())
}

/** The languages of the slips, in the order a tap goes through them. */
export const SLIP_LANGUAGES: SlipLanguage[] = ['both', 'chinese', 'ticket']

export function nextLanguage(language: SlipLanguage): SlipLanguage {
  return SLIP_LANGUAGES[(SLIP_LANGUAGES.indexOf(language) + 1) % SLIP_LANGUAGES.length]
}

/** A new printer at the end, 80 mm paper, slips in both languages. Ids are never reused within a draft. */
export function addPrinter(list: SlipPrinters, name: string, address: string): SlipPrinters {
  const id = Math.max(0, ...list.printers.map((p) => p.id)) + 1
  const printer: SlipPrinter = {
    id,
    name: name.trim(),
    address: address.trim(),
    paperMm: 80,
    language: 'both',
  }
  return { ...list, printers: [...list.printers, printer] }
}

/** Without the printer and the routes to it: its products go to the first printer again. */
export function removePrinter(list: SlipPrinters, id: number): SlipPrinters {
  const kept = (routes: SlipRoute[]) => routes.filter((r) => r.printerId !== id)
  return {
    printers: list.printers.filter((p) => p.id !== id),
    categories: kept(list.categories),
    products: kept(list.products),
  }
}

/** The routes with `id` sent to `printerId`, or following the default again (null). */
export function withRoute(routes: SlipRoute[], id: number, printerId: number | null): SlipRoute[] {
  const others = routes.filter((r) => r.id !== id)
  return printerId === null ? others : [...others, { id, printerId }]
}

/** The printer a route names, or null. */
export function routeOf(routes: SlipRoute[], id: number): number | null {
  return routes.find((r) => r.id === id)?.printerId ?? null
}

/** The printer that gets a category: its route, else the first of the list. */
export function categoryPrinter(list: SlipPrinters, categoryId: number): number | null {
  return routeOf(list.categories, categoryId) ?? list.printers[0]?.id ?? null
}
