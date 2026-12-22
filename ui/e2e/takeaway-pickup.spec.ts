import { test, expect, type Page } from '@playwright/test'
import {
  mockTauriIPC,
  ipcCalls,
  overrideIPC,
  tapUserTile,
  DEFAULT_USER,
  DEFAULT_ORDER,
  DEFAULT_CART_LINE,
  DEFAULT_CATEGORY,
  DEFAULT_MENU_ITEM,
} from './fixtures/mock-ipc'

// "À emporter, payer au retrait": the kitchen gets the takeaway before the customer pays. The
// button exists only on an installation that has it (off by default); it asks for the time
// (optional), then sends the order. The Tables screen lists the orders to collect.

const TAKEAWAY = { ...DEFAULT_ORDER, order_type: 'takeaway', table_number: null }
const TAG = {
  orderId: 1,
  day: '2026-12-22',
  number: 61,
  label: 'E-61',
  customerName: null,
  customerPhone: null,
  payOnCollection: false,
  pickupTime: null,
}
const LINE = { ...DEFAULT_CART_LINE, id: 1, unsent_quantity: 1 }
const SETTINGS = {
  trainingMode: false,
  printerAddress: null,
  fdmUrl: 'http://127.0.0.1:8080/graphql',
  posId: 'CPOS0031234567',
  terminalId: 'T1',
  restaurantName: 'Test',
  language: 'fr',
  posSwVersion: 'pili-pos/1.0.0',
  configProblems: [],
}

async function toTakeaway(page: Page, extra: Record<string, unknown> = {}, enabled = true) {
  await mockTauriIPC(page, {
    login: () => DEFAULT_USER,
    list_users: () => [DEFAULT_USER],
    get_settings: enabled ? () => ({ ...SETTINGS, takeawayPayOnCollection: true }) : () => SETTINGS,
    create_order: () => TAKEAWAY,
    get_order: () => TAKEAWAY,
    list_cart_lines: () => [LINE],
    get_categories: () => [DEFAULT_CATEGORY],
    get_menu_items: () => [DEFAULT_MENU_ITEM],
    get_takeaway_tag: () => TAG,
    ...extra,
  })
  await page.goto('/')
  await tapUserTile(page)
  await page.waitForURL(/tables/u)
  await page.locator('.new-takeaway-btn').click()
  await page.waitForURL(/order/u)
  // The cart of a new takeaway starts empty: a product fills it.
  await page.locator('.item-btn').first().click()
  await expect(page.locator('.cart-empty')).toHaveCount(0)
}

async function tapDigits(page: Page, digits: string) {
  for (const d of digits) {
    await page.locator('.numpad .key', { hasText: new RegExp(`^${d}$`, 'u') }).click()
  }
}

test('without the option a takeaway is paid at once', async ({ page }) => {
  await toTakeaway(page, {}, false)
  await expect(page.locator('.checkout-btn')).toBeVisible()
  await expect(page.getByTestId('pickup-btn')).toHaveCount(0)
})

test('"Payer au retrait" takes the time, then sends the order to the kitchen', async ({ page }) => {
  await toTakeaway(page)
  const button = page.getByTestId('pickup-btn')
  await expect(button).toHaveText('Payer au retrait')
  expect((await button.boundingBox())?.height).toBeGreaterThanOrEqual(48)
  await button.click()
  await expect(page.getByRole('dialog', { name: 'À emporter, payer au retrait' })).toBeVisible()
  await tapDigits(page, '2460')
  await expect(page.getByTestId('pickup-ok')).toBeDisabled()
  await page.locator('.numpad .key-clear').click()
  await tapDigits(page, '1930')
  await expect(page.getByTestId('pickup-time-value')).toHaveText('19:30')
  await page.getByTestId('pickup-ok').click()

  await expect(page.getByTestId('cart-pickup-time')).toHaveText('Retrait 19:30')
  expect(await ipcCalls(page, 'set_takeaway_pickup')).toEqual([
    { orderId: 1, payOnCollection: true, pickupTime: '19:30' },
  ])
  expect(await ipcCalls(page, 'leave_order')).toEqual([{ orderId: 1, reason: 'send_to_kitchen' }])
  // From now on it behaves like a table: a kitchen button (nothing left to send) and the payment as
  // the main action; no provisional bill.
  await expect(page.getByTestId('pickup-btn')).toHaveCount(0)
  await expect(page.locator('.kitchen-btn')).toBeDisabled()
  await expect(page.locator('.checkout-btn')).toBeEnabled()
  await expect(page.getByText('Addition', { exact: true })).toHaveCount(0)
})

test('the time is optional and can be added later without sending again', async ({ page }) => {
  await toTakeaway(page)
  await page.getByTestId('pickup-btn').click()
  await page.getByTestId('pickup-no-time').click()
  await expect(page.getByTestId('cart-pickup-time')).toHaveText('Heure du retrait')
  await page.getByTestId('cart-pickup-time').click()
  await tapDigits(page, '1815')
  await page.getByTestId('pickup-ok').click()
  await expect(page.getByTestId('cart-pickup-time')).toHaveText('Retrait 18:15')
  expect(await ipcCalls(page, 'leave_order')).toHaveLength(1)
})

test('a refusal sends nothing', async ({ page }) => {
  await toTakeaway(page)
  await overrideIPC(page, 'set_takeaway_pickup', { __reject: 'takeaway_pickup_disabled' })
  await page.getByTestId('pickup-btn').click()
  await page.getByTestId('pickup-no-time').click()
  await expect(page.locator('.toast', { hasText: 'Payer au retrait' })).toBeVisible()
  expect(await ipcCalls(page, 'leave_order')).toHaveLength(0)
  await expect(page.getByTestId('pickup-btn')).toBeVisible()
})

const COLLECT = {
  orderId: 1,
  createdAt: '2026-12-22 17:00:00',
  lineCount: 2,
  totalCents: 1500,
  number: 61,
  label: 'E-61',
  customerName: 'Dupont',
  payOnCollection: true,
  pickupTime: '19:30',
}

test('the Tables screen marks the orders to collect with their time', async ({ page }) => {
  await mockTauriIPC(page, {
    list_users: () => [DEFAULT_USER],
    list_open_takeaways: () => [
      COLLECT,
      { ...COLLECT, orderId: 2, label: 'E-62', pickupTime: null },
      { ...COLLECT, orderId: 3, label: 'E-63', payOnCollection: false, pickupTime: null },
    ],
  })
  await page.goto('/')
  await tapUserTile(page)
  await page.waitForURL(/tables/u)
  await expect(page.locator('.takeaway-card')).toHaveCount(3)
  await expect(page.getByTestId('takeaway-pickup')).toHaveText(['À retirer · 19:30', 'À retirer'])
})

test('an order cancelled after the kitchen got it is closed from its empty cart', async ({
  page,
}) => {
  await mockTauriIPC(page, {
    login: () => DEFAULT_USER,
    list_users: () => [DEFAULT_USER],
    get_order: () => TAKEAWAY,
    list_cart_lines: () => [],
    get_categories: () => [DEFAULT_CATEGORY],
    get_menu_items: () => [DEFAULT_MENU_ITEM],
    get_takeaway_tag: () => ({ ...TAG, payOnCollection: true }),
    list_open_takeaways: () => [{ ...COLLECT, lineCount: 0, totalCents: 0 }],
  })
  await page.goto('/')
  await tapUserTile(page)
  await page.waitForURL(/tables/u)
  await page.locator('.takeaway-card').click()
  await page.waitForURL(/order/u)
  await page.getByTestId('pickup-close').click()
  await page.waitForURL(/tables/u)
  const calls = await ipcCalls(page, 'checkout')
  expect(calls).toHaveLength(1)
  expect(calls[0]).toMatchObject({ orderId: 1, payments: [] })
})
