import { test, expect, type Page } from '@playwright/test'
import {
  mockTauriIPC,
  DEFAULT_USER,
  emitTauriEvent,
  ipcCalls,
  live,
  loginAndGoto,
  overrideIPC,
} from './fixtures/mock-ipc'

// The menu sync panel (catalog sync step 4): shown to managers whenever pili_api is set up,
// with online orders switched on or off; the state in plain words, the last sync, one button
// with its result toast, and the changes that did not take.

const STATUS = {
  configured: true,
  baseline: 'done',
  pending: 0,
  last_sync_at: '2026-12-12 09:05:00',
  error: null,
  error_detail: null,
  held: 0,
  rejected: 0,
  refused: [],
  waiting_link: 0,
  waiting_keys: [],
  publish: null,
}

const OUTCOME = {
  baseline_sent: false,
  sent: 3,
  applied_remote: 3,
  superseded: 0,
  invalid: 0,
  received: 2,
  applied_local: 2,
  kept_local: 0,
  held: 0,
  rejected: 0,
  pending: 0,
  snapshot_applied: false,
  snapshot_kept_local: 0,
  snapshot_pushed_creates: 0,
  baseline: 'done',
  first_sync_done: false,
  waiting_link: 0,
  publish: null,
  publish_skipped: null,
  error: null,
  error_detail: null,
}

async function settings(page: Page, over: Record<string, unknown> = {}) {
  await mockTauriIPC(page, {
    login: () => DEFAULT_USER,
    list_users: () => [DEFAULT_USER],
    // Online orders switched OFF: the online orders panel is gone, the menu sync stays.
    get_integrations: () => ({ hubrise_enabled: false, online_orders_open: 0, hubrise_log: [] }),
    catalog_sync_status: () => STATUS,
    sync_catalog_now: () => OUTCOME,
    ...(over as Record<string, never>),
  })
  await loginAndGoto(page, '/settings')
}

const panel = (page: Page) => page.getByTestId('menu-sync-panel')

test.describe('Settings - menu sync', () => {
  test('shown with online orders off: up to date, with its last sync in Brussels time', async ({
    page,
  }) => {
    await settings(page)
    await expect(page.locator('.hubrise-section')).toHaveCount(0)
    await expect(panel(page).locator('h2')).toHaveText('Synchronisation du menu')
    await expect(page.getByTestId('menu-sync-state')).toHaveText('Menu à jour')
    // 09:05 UTC is 10:05 in Brussels in December.
    await expect(page.getByTestId('menu-sync-last')).toHaveText('12/12 10:05')
    expect(await ipcCalls(page, 'sync_catalog_now')).toHaveLength(0)
  })

  test('hidden without pili_api, and for a cashier', async ({ page }) => {
    await settings(page, { catalog_sync_status: () => ({ ...STATUS, configured: false }) })
    await expect(page.getByTestId('menu-editor-panel')).toBeVisible()
    // Hidden only once the status said so (before, a loading row shows).
    await expect
      .poll(async () => (await ipcCalls(page, 'catalog_sync_status')).length)
      .toBeGreaterThan(0)
    await expect(panel(page)).toHaveCount(0)
  })

  test('a cashier does not see the panel', async ({ page }) => {
    const cashier = { ...DEFAULT_USER, role: 'cashier' }
    await settings(page, { login: () => cashier, list_users: () => [cashier] })
    await expect(page.locator('.toggle').first()).toBeVisible()
    await expect(panel(page)).toHaveCount(0)
  })

  test('changes waiting, then "Synchroniser le menu" sends them and says what went', async ({
    page,
  }) => {
    await settings(page, { catalog_sync_status: () => ({ ...STATUS, pending: 3 }) })
    await expect(page.getByTestId('menu-sync-state')).toHaveText(
      '3 modification(s) en attente d’envoi',
    )
    await overrideIPC(page, 'catalog_sync_status', STATUS)
    await page.getByTestId('menu-sync-now').click()
    await expect(
      page.locator('.toast', { hasText: 'Menu synchronisé : 3 envoyée(s), 2 reçue(s)' }),
    ).toBeVisible()
    expect(await ipcCalls(page, 'sync_catalog_now')).toHaveLength(1)
    await expect(page.getByTestId('menu-sync-state')).toHaveText('Menu à jour')
  })

  test('the button shows a spinner while the pass runs and takes one press', async ({ page }) => {
    await settings(page)
    // A pass that answers after a while; the calls are counted here.
    await page.evaluate((outcome) => {
      const w = window as any
      const tauri = w.__TAURI_INTERNALS__
      const prev = tauri.invoke
      w.__syncCalls = 0
      tauri.invoke = (cmd: string, args?: unknown) => {
        if (cmd !== 'sync_catalog_now') return prev(cmd, args)
        w.__syncCalls += 1
        return new Promise((r) => {
          setTimeout(() => {
            r(outcome)
          }, 800)
        })
      }
    }, OUTCOME)
    const button = page.getByTestId('menu-sync-now')
    await button.click()
    await expect(button).toBeDisabled()
    // A second press while the pass runs does nothing.
    await button.click({ force: true })
    await button.dispatchEvent('click')
    await expect(button).toContainText('Synchronisation…')
    await expect(button.locator('.spinner')).toBeVisible()
    await expect(button).toBeEnabled()
    await expect(button).toHaveText('Synchroniser le menu')
    expect(await page.evaluate(() => (window as any).__syncCalls)).toBe(1)
  })

  test('offline: the panel says the changes will go later, the pass says why', async ({ page }) => {
    await settings(page, {
      catalog_sync_status: () => ({
        ...STATUS,
        pending: 2,
        error: 'hubrise_unreachable',
        error_detail: 'error sending request',
      }),
      sync_catalog_now: () => ({
        ...OUTCOME,
        sent: 0,
        applied_remote: 0,
        received: 0,
        applied_local: 0,
        pending: 2,
        error: 'hubrise_unreachable',
        error_detail: 'error sending request',
      }),
    })
    await expect(page.getByTestId('menu-sync-state')).toHaveText(
      'Hors ligne : les modifications partiront au retour de la connexion',
    )
    await expect(page.getByTestId('menu-sync-pending')).toHaveText(
      '2 modification(s) en attente d’envoi',
    )
    await expect(page.getByTestId('menu-sync-error')).toContainText('error sending request')
    await page.getByTestId('menu-sync-now').click()
    await expect(
      page
        .locator('.toast', { hasText: 'Le serveur Pili ne répond pas' })
        .filter({ hasText: 'error sending' }),
    ).toBeVisible()
  })

  test('a refused token: red, and the button says the installer must act', async ({ page }) => {
    await settings(page, {
      catalog_sync_status: () => ({ ...STATUS, error: 'hubrise_not_connected' }),
    })
    await expect(page.getByTestId('menu-sync-state')).toHaveText(
      'Liaison refusée par le serveur Pili',
    )
    await expect(page.getByTestId('menu-sync-state')).toHaveClass(/status-err/u)
    await overrideIPC(page, 'sync_catalog_now', { __reject: 'hubrise_not_connected' })
    await page.getByTestId('menu-sync-now').click()
    await expect(
      page.locator('.toast', { hasText: 'Le serveur Pili refuse la clé de cette caisse' }),
    ).toBeVisible()
    // The status is read again after the refusal.
    await expect
      .poll(async () => (await ipcCalls(page, 'catalog_sync_status')).length)
      .toBeGreaterThan(1)
  })

  test('the changes that did not take are listed with name, field, value and reason', async ({
    page,
  }) => {
    await settings(page, {
      catalog_sync_status: () => ({
        ...STATUS,
        held: 1,
        rejected: 1,
        refused: [
          {
            origin: 'dashboard',
            entity: 'item',
            key: 'pos-i12',
            name: 'Maki saumon',
            field: 'vat_eat_in',
            value: '"E"',
            outcome: 'invalid',
            reason: 'vat_code: E',
            at: '2026-12-12 09:00:00',
          },
          {
            origin: 'pos',
            entity: 'item',
            key: 'pos-i13',
            name: null,
            field: 'price_cents',
            value: '1250',
            outcome: 'superseded',
            reason: null,
            at: '2026-12-12 08:00:00',
          },
        ],
      }),
      sync_catalog_now: () => ({ ...OUTCOME, rejected: 1 }),
    })
    const rows = page.getByTestId('menu-sync-refused').locator('li')
    await expect(rows).toHaveCount(2)
    await expect(rows.nth(0)).toContainText('Maki saumon')
    await expect(rows.nth(0)).toContainText('Tableau de bord')
    await expect(rows.nth(0)).toContainText('TVA sur place → E')
    await expect(rows.nth(0)).toContainText('Refusée · vat_code: E')
    await expect(rows.nth(1)).toContainText('Produit · pos-i13')
    await expect(rows.nth(1)).toContainText('Caisse')
    await expect(rows.nth(1)).toContainText('prix → 12,50')
    await expect(rows.nth(1)).toContainText('Une modification plus récente a gagné')
    // `at` in Brussels time.
    await expect(rows.nth(0).getByTestId('menu-sync-refused-at')).toHaveText('12/12 10:00')
    await expect(rows.nth(1).getByTestId('menu-sync-refused-at')).toHaveText('12/12 09:00')
    await expect(page.getByTestId('menu-sync-held')).toContainText('1 modification(s)')
    await expect(page.getByTestId('menu-sync-rejected')).toContainText(
      '1 modification(s) du tableau de bord refusée(s)',
    )
    await page.getByTestId('menu-sync-now').click()
    await expect(
      page.locator('.toast', { hasText: '1 modification(s) non prise(s)' }),
    ).toBeVisible()
  })

  test('a change pulled by the worker reads the status again', async ({ page }) => {
    await settings(page)
    await expect(panel(page)).toBeVisible()
    const reads = (await ipcCalls(page, 'catalog_sync_status')).length
    await emitTauriEvent(page, 'menu-changed', { applied: 1 })
    await expect
      .poll(async () => (await ipcCalls(page, 'catalog_sync_status')).length)
      .toBeGreaterThan(reads)
  })

  test('a loading row until the status is read, then the panel', async ({ page }) => {
    await settings(page, {
      catalog_sync_status: live(
        () =>
          new Promise((r) => {
            setTimeout(() => {
              r({
                configured: true,
                baseline: 'done',
                pending: 0,
                last_sync_at: null,
                error: null,
                error_detail: null,
                held: 0,
                rejected: 0,
                refused: [],
                waiting_link: 0,
                waiting_keys: [],
                publish: null,
              })
            }, 1500)
          }),
      ),
    })
    await expect(page.getByTestId('menu-sync-loading')).toContainText('Lecture de l’état')
    await expect(page.getByTestId('menu-sync-now')).toHaveCount(0)
    await expect(page.getByTestId('menu-sync-state')).toHaveText('Menu à jour')
    await expect(page.getByTestId('menu-sync-loading')).toHaveCount(0)
  })

  test('a status that cannot be read: its error and a retry, never a vanished panel', async ({
    page,
  }) => {
    await settings(page, {
      catalog_sync_status: live(() => {
        const w = window as any
        w.__statusCalls = (w.__statusCalls ?? 0) + 1
        if (w.__statusCalls === 1) return Promise.reject('internal_error|detail=db locked')
        return {
          configured: true,
          baseline: 'done',
          pending: 0,
          last_sync_at: null,
          error: null,
          error_detail: null,
          held: 0,
          rejected: 0,
          refused: [],
          waiting_link: 0,
          waiting_keys: [],
          publish: null,
        }
      }),
    })
    await expect(panel(page)).toBeVisible()
    await expect(page.getByTestId('menu-sync-load-error')).toContainText(
      'L’état de la synchronisation n’a pas pu être lu.',
    )
    await expect(page.getByTestId('menu-sync-loading')).toHaveCount(0)
    await page.getByTestId('menu-sync-retry').click()
    await expect(page.getByTestId('menu-sync-load-error')).toHaveCount(0)
    await expect(page.getByTestId('menu-sync-state')).toHaveText('Menu à jour')
  })

  test('the status is read again every 30 seconds while the panel is shown', async ({ page }) => {
    await page.clock.install()
    await settings(page)
    await expect(page.getByTestId('menu-sync-state')).toHaveText('Menu à jour')
    // The next reads answer 4 changes waiting (the override answers before the call log).
    await overrideIPC(page, 'catalog_sync_status', { ...STATUS, pending: 4 })
    await page.clock.fastForward(10_000)
    await expect(page.getByTestId('menu-sync-state')).toHaveText('Menu à jour')
    await page.clock.fastForward(21_000)
    await expect(page.getByTestId('menu-sync-state')).toHaveText(
      '4 modification(s) en attente d’envoi',
    )
  })

  test('each menu sync failure has its own words, none about online orders', async ({ page }) => {
    for (const [code, state, text] of [
      ['catalog_sync_refused', 'Synchronisation en erreur', 'a refusé les modifications du menu'],
      ['catalog_sync_held', 'Synchronisation en pause', 'Synchronisation du menu en pause'],
      ['catalog_sync_failed', 'Synchronisation en erreur', 'La synchronisation du menu a échoué'],
    ] as const) {
      await settings(page, {
        catalog_sync_status: () => ({ ...STATUS, error: code, error_detail: 'pili-api 403' }),
      })
      await expect(page.getByTestId('menu-sync-state')).toContainText(state)
      const banner = page.getByTestId('menu-sync-error')
      await expect(banner).toContainText(text)
      await expect(banner).toContainText('pili-api 403')
      await expect(banner).not.toContainText('commandes en ligne')
    }
  })

  test('the first sync onto the dashboard menu says it is done', async ({ page }) => {
    await settings(page, {
      catalog_sync_status: () => ({ ...STATUS, baseline: 'pending_pull' }),
      sync_catalog_now: () => ({
        ...OUTCOME,
        sent: 0,
        received: 0,
        snapshot_applied: true,
        first_sync_done: true,
      }),
    })
    await expect(page.getByTestId('menu-sync-state')).toHaveText(
      'Première synchronisation pas encore faite',
    )
    await overrideIPC(page, 'catalog_sync_status', STATUS)
    await page.getByTestId('menu-sync-now').click()
    await expect(
      page.locator('.toast', { hasText: 'Première synchronisation faite' }),
    ).toBeVisible()
    await expect(page.getByTestId('menu-sync-state')).toHaveText('Menu à jour')
  })

  test('refused values in words: yes or no, language names, allergen names', async ({ page }) => {
    const row = (field: string, value: string) => ({
      origin: 'dashboard',
      entity: 'item',
      key: 'pos-i12',
      name: 'Maki saumon',
      field,
      value,
      outcome: 'invalid',
      reason: null,
      at: null,
    })
    await settings(page, {
      catalog_sync_status: () => ({
        ...STATUS,
        refused: [
          row('kitchen', 'true'),
          row('open_price', 'false'),
          row('names.zh', '"三文鱼卷"'),
          row('allergens', '{"contains":["fish","soybeans"],"may_contain":["sesame"]}'),
          row('allergens', '{"contains":[],"may_contain":[]}'),
        ],
      }),
    })
    const rows = page.getByTestId('menu-sync-refused').locator('li')
    await expect(rows).toHaveCount(5)
    await expect(rows.nth(0)).toContainText('bon de cuisine → Oui')
    await expect(rows.nth(1)).toContainText('prix libre → Non')
    await expect(rows.nth(2)).toContainText('nom (chinois) → 三文鱼卷')
    await expect(rows.nth(3)).toContainText(
      'allergènes → Contient : Poissons, Soja · Traces possibles : Sésame',
    )
    await expect(rows.nth(4)).toContainText('allergènes → Aucun allergène')
    await expect(rows.nth(0).getByTestId('menu-sync-refused-at')).toHaveCount(0)
  })

  test('pili-api step 6b: a press asks for a publish, held changes wait for a link', async ({
    page,
  }) => {
    const publish = {
      request_id: 'r-1',
      requested_by: 'Marie',
      requested_at: '2026-12-12 09:10:00',
      state: 'queued',
      reason: null,
      publish_id: 'p-1',
      changes_version: 7,
      published_at: null,
      error: null,
      error_code: null,
      checked_at: null,
    }
    await settings(page, {
      catalog_sync_status: () => ({
        ...STATUS,
        pending: 1,
        waiting_link: 1,
        waiting_keys: [{ entity: 'item', key: 'pos-i12', name: 'Maki saumon', message: null }],
        publish,
      }),
      sync_catalog_now: () => ({ ...OUTCOME, publish }),
    })
    await expect(panel(page).getByTestId('menu-sync-waiting-link')).toContainText('1 modification')
    await expect(panel(page).getByTestId('menu-sync-waiting-keys')).toContainText('Maki saumon')
    await expect(panel(page).getByTestId('menu-sync-publish-state')).toHaveText('En file d’attente')
    await expect(panel(page).getByTestId('menu-sync-publish-by')).toContainText('Marie')
    await panel(page).getByTestId('menu-sync-now').click()
    await expect(page.getByText('Menu synchronisé, publication demandée')).toBeVisible()
  })
})
