import { test, expect, type Page } from '@playwright/test'
import {
  mockTauriIPC,
  ipcCalls,
  overrideIPC,
  tapUserTile,
  DEFAULT_USER,
  DEFAULT_CATEGORY,
  DEFAULT_MENU_ITEM,
} from './fixtures/mock-ipc'

// Several bar / kitchen printers: the Settings panel (printers, a printer per category, an
// exception per product) and the slips that did not come out, in the sheet of the kitchen light.

const CASHIER = { ...DEFAULT_USER, insz: '84022899837', name: 'Elisa Serveuse', role: 'cashier' }
const TWO = {
  printers: [
    { id: 1, name: 'Bar', address: '10.0.0.1', paperMm: 80, language: 'ticket' },
    { id: 2, name: 'Sushi', address: '10.0.0.2', paperMm: 80, language: 'both' },
  ],
  categories: [],
  products: [],
}

async function toTables(page: Page, extra: Record<string, unknown> = {}, user = DEFAULT_USER) {
  await mockTauriIPC(page, {
    login: () => user,
    list_users: () => [user],
    get_categories: () => [DEFAULT_CATEGORY],
    get_menu_items: () => [DEFAULT_MENU_ITEM],
    ...extra,
  })
  await page.goto('/')
  await tapUserTile(page)
  await page.waitForURL(/tables/u)
}

async function toSettings(page: Page, extra: Record<string, unknown> = {}, user = DEFAULT_USER) {
  await toTables(page, extra, user)
  await page.evaluate(() => {
    window.location.hash = '/settings'
  })
  await page.waitForURL(/settings/u)
}

async function type(page: Page, text: string) {
  const pad = page.locator('.keypad-modal')
  for (const ch of text) {
    const escaped = ch.replace('.', String.raw`\.`)
    await pad.locator('.key', { hasText: new RegExp(`^${escaped}$`, 'u') }).click()
  }
  await pad.locator('.act-btn.primary').click()
}

test.describe('The printers panel of Settings', () => {
  test('is for a manager only', async ({ page }) => {
    await toSettings(page, {}, CASHIER)
    await expect(page.locator('.workers-section')).toBeVisible()
    await expect(page.getByTestId('slip-printers-panel')).toHaveCount(0)
  })

  test('adding asks the name, then the address, and saves', async ({ page }) => {
    await toSettings(page)
    await expect(page.getByTestId('slip-printers-empty')).toBeVisible()
    await page.getByTestId('slip-printers-add').click()
    await type(page, 'bar')
    await type(page, '10.0.0.1')
    await page.getByTestId('slip-printers-save').click()
    const [call] = await ipcCalls(page, 'set_slip_printers')
    expect(call.input).toEqual({
      printers: [{ id: 1, name: 'bar', address: '10.0.0.1', paperMm: 80, language: 'both' }],
      categories: [],
      products: [],
    })
    await expect(page.getByTestId('slip-printers-saved')).toBeVisible()
  })

  test('a category goes to a printer and a product to another', async ({ page }) => {
    await toSettings(page, { get_slip_printers: () => TWO })
    const category = page.getByTestId(`slip-category-${DEFAULT_CATEGORY.id}`)
    await expect(category.getByRole('radio', { name: 'Bar' })).toHaveAttribute(
      'aria-checked',
      'true',
    )
    await category.getByRole('radio', { name: 'Sushi' }).click()
    await category.getByTestId('slip-category-open').click()
    const product = page.getByTestId(`slip-product-${DEFAULT_MENU_ITEM.id}`)
    await product.getByRole('radio', { name: 'Bar' }).click()
    await page.getByTestId('slip-printers-save').click()
    const [call] = await ipcCalls(page, 'set_slip_printers')
    expect(call.input.categories).toEqual([{ id: DEFAULT_CATEGORY.id, printerId: 2 }])
    expect(call.input.products).toEqual([{ id: DEFAULT_MENU_ITEM.id, printerId: 1 }])
  })

  test('a tap on the language goes to the next one', async ({ page }) => {
    await toSettings(page, { get_slip_printers: () => TWO })
    const language = page.getByTestId('slip-printer-2').getByTestId('slip-printer-language')
    await expect(language).toHaveText('Chinois + ticket')
    await language.click()
    await expect(language).toHaveText('Chinois')
    await page.getByTestId('slip-printers-save').click()
    const [call] = await ipcCalls(page, 'set_slip_printers')
    const languages = call.input.printers.map((p: { language: string }) => p.language)
    expect(languages).toEqual(['ticket', 'chinese'])
  })

  test('removing a printer drops its routes', async ({ page }) => {
    await toSettings(page, {
      get_slip_printers: () => ({ ...TWO, categories: [{ id: 1, printerId: 2 }] }),
    })
    await page.getByTestId('slip-printer-2').getByTestId('slip-printer-remove').click()
    await page.getByTestId('slip-printers-save').click()
    const [call] = await ipcCalls(page, 'set_slip_printers')
    expect(call.input.printers).toHaveLength(1)
    expect(call.input.categories).toEqual([])
  })
})

test.describe('A slip that did not come out', () => {
  test('waits under the kitchen light and prints again', async ({ page }) => {
    await toTables(page, {
      check_kitchen_printer: () => false,
      check_slip_printers: () => [
        { id: 1, name: 'Bar', connected: true },
        { id: 2, name: 'Sushi', connected: false },
      ],
      list_failed_slips: () => [{ id: 7, printerName: 'Sushi', label: 'A-19', time: '12:09' }],
    })
    await page.getByTestId('light-kitchen').click()
    await expect(page.getByTestId('device-sheet-reason')).toContainText('Sushi')
    const slip = page.getByTestId('failed-slip')
    await expect(slip).toContainText('A-19')
    await expect(slip).toContainText('Sushi')
    await overrideIPC(page, 'list_failed_slips', [])
    await slip.getByTestId('failed-slip-reprint').click()
    await expect(page.getByTestId('failed-slip')).toHaveCount(0)
    expect(await ipcCalls(page, 'reprint_failed_slip')).toEqual([{ id: 7 }])
  })
})
