/**
 * Layer 3, online orders: the REAL pili-pos binary (certification
 * build, online orders switched on in pos.json) against the fake
 * pili-api (pos-pili-api-mock), pos-fdm-mock and pos-printer-mock,
 * driven over WebDriver (tauri-driver + WebKitWebDriver), offline.
 *
 * One session, one app launch, each step starting where the previous
 * left: a prepaid platform order pulled ("Actualiser les commandes"),
 * accepted and signed N; an unpaid webshop order accepted (P) and
 * cashed in at handover (N); an order rejected with a reason (nothing
 * signed); the manager syncing the menu (PUT /catalog) and marking a
 * product sold out (PUT /inventory).
 *
 * Run by scripts/e2e_online_orders.sh (Docker, or --native), which
 * seeds the database (e2e/fixtures/seed_online_orders.sql and the fake
 * pili-api's seed menu), starts the three mocks, Xvfb and tauri-driver.
 * Skipped elsewhere, so the CI integration job's glob leaves it out:
 *
 *   TAURI_DRIVER_URL=http://127.0.0.1:4444 PILI_POS_BINARY=... \
 *   PILI_API_MOCK_URL=http://127.0.0.1:3001 FDM_MOCK_URL=http://127.0.0.1:8081 \
 *   PRINTER_JOBS_URL=http://127.0.0.1:9180 PILI_POS_DB=.../pos.db \
 *   node --test e2e/real-binary/online_orders.test.mjs
 */
import { after, before, test } from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'

const DRIVER = process.env.TAURI_DRIVER_URL
const BINARY = process.env.PILI_POS_BINARY
const PILI_API = process.env.PILI_API_MOCK_URL
const FDM = process.env.FDM_MOCK_URL
const PRINTER = process.env.PRINTER_JOBS_URL
const DB = process.env.PILI_POS_DB
const ELEMENT = 'element-6066-11e4-a52e-4f735466cecf'
const skip =
  DRIVER && BINARY && PILI_API && FDM && PRINTER && DB
    ? false
    : 'needs the mocks and the binary of scripts/e2e_online_orders.sh'

/** The seeded manager (ui/e2e/fixtures/seed_online_orders.sql). */
const MANAGER = { name: 'Gerant E2E', insz: '94060242576', pin: '1234' }

let session

// ── WebDriver ───────────────────────────────────────────────────

async function wd(method, path, body) {
  const res = await fetch(`${DRIVER}${path}`, {
    method,
    headers: { 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  const json = await res.json()
  if (!res.ok) throw new Error(`${method} ${path}: ${JSON.stringify(json.value)}`)
  return json.value
}

const cmd = (method, path, body) => wd(method, `/session/${session}${path}`, body)
function elementId(ref) {
  const id = ref?.[ELEMENT]
  if (!id) throw new Error(`unexpected element reference: ${JSON.stringify(ref)}`)
  return id
}
const findAll = async (css) =>
  (await cmd('POST', '/elements', { using: 'css selector', value: css })).map(elementId)
const js = (script, ...args) => cmd('POST', '/execute/sync', { script, args })
// textContent: WebKitWebDriver's rendered text drops line-clamped text.
const text = async (id) =>
  (await js('return arguments[0].textContent;', { [ELEMENT]: id })).replace(/\s+/gu, ' ').trim()
const click = (id) => cmd('POST', `/element/${id}/click`, {})
const go = (hash) => js(`window.location.hash = ${JSON.stringify(hash)};`)

async function waitFor(what, probe, timeoutMs = 30_000) {
  const end = Date.now() + timeoutMs
  let last
  while (Date.now() < end) {
    try {
      last = await probe()
      if (last) return last
    } catch (e) {
      last = e
    }
    await new Promise((r) => {
      setTimeout(r, 300)
    })
  }
  throw new assert.AssertionError({ message: `timed out waiting for ${what} (last: ${last})` })
}

/** The first `css` match whose text contains `label`. */
async function find(css, label) {
  for (const id of await findAll(css)) {
    if (label === undefined || (await text(id)).includes(label)) return id
  }
  return null
}
const waitFind = (css, label, timeoutMs) =>
  waitFor(`${css}${label ? ` "${label}"` : ''}`, () => find(css, label), timeoutMs)
async function tap(css, label, timeoutMs) {
  await click(await waitFind(css, label, timeoutMs))
}

// ── Mocks and the POS database ─────────────────────────────────

async function http(method, url, body) {
  const res = await fetch(url, {
    method,
    headers: { 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  const raw = await res.text()
  if (!res.ok) throw new Error(`${method} ${url}: ${res.status} ${raw}`)
  return raw ? JSON.parse(raw) : null
}
/** The fake pili-api's control API (crates/pos-pili-api-mock). */
const mock = (method, path, body) => http(method, `${PILI_API}/mock${path}`, body)
const inject = async (template) => (await mock('POST', '/orders', { template })).id
/** What the POS sent pili-api for an order: `{ order, patches, statuses }`. */
const seen = (id) => mock('GET', `/orders/${id}`)

/** The FDM signing calls the mock answered (not the status queries), oldest first. */
async function signCalls() {
  const log = await http('GET', `${FDM}/mock/requests`)
  return (Array.isArray(log) ? log : (log.requests ?? [])).filter((r) =>
    (r.operation ?? '').startsWith('sign'),
  )
}
/** The last signing call, to tell a new one (the mock keeps its last 100 calls). */
const lastSign = async () => JSON.stringify((await signCalls()).at(-1) ?? null)

/** Rows of the POS database (read-only; the app keeps it in WAL). */
function sql(query) {
  const out = execFileSync('sqlite3', ['-readonly', '-json', DB, query], { encoding: 'utf8' })
  return out.trim() ? JSON.parse(out) : []
}
/** The P and N of an online order, as the POS links them. */
function eventsOf(id) {
  return sql(
    `SELECT f.event_type, f.short_signature, f.event_data_json
       FROM fiscal_events f JOIN webshop_orders w
         ON f.id IN (w.p_event_id, w.n_event_id, w.refund_event_id)
      WHERE w.hubrise_order_id = '${id}' ORDER BY f.id`,
  ).map((e) => ({ ...e, request: JSON.parse(e.event_data_json) }))
}
/** The event's cost center, as `{ type, reference }`. */
function costCenter(e) {
  const found = /"costCenter":\{[^}]*\}/u.exec(e.event_data_json)
  const cc = found && JSON.parse(`{${found[0]}}`).costCenter
  return cc && { type: cc.type, reference: cc.reference }
}
const paymentTypes = (e) => (e.request.financials ?? []).map((p) => p.type)

/** The card of `column` showing `total` (each template has its own). */
const cardOf = (column, total) => find(`.column-${column} .card`, total)
const inCard = async (card, css, label) => {
  for (const id of (
    await cmd('POST', `/element/${card}/elements`, { using: 'css selector', value: css })
  ).map(elementId)) {
    if (label === undefined || (await text(id)).includes(label)) return id
  }
  return null
}

/** "Actualiser les commandes" in Settings, then the board. */
async function pull() {
  await go('/settings')
  await tap('[data-testid="online-orders-pull"]', 'Actualiser les commandes')
  await waitFind('.toast', 'commande(s) reçue(s)')
  await go('/webshop-orders')
}

/** The manager's session: logs in with the PIN when the login screen shows. */
async function loggedIn() {
  // The login route is "#/" (or no hash at all at launch).
  const onLogin = async () => /#\/?$|^[^#]*$/u.test(await cmd('GET', '/url'))
  if (!(await onLogin()) && !(await find('.user-btn', MANAGER.name))) return
  await tap('.user-btn', MANAGER.name)
  for (const digit of MANAGER.pin) await tap('.pin-overlay .nk', digit)
  await waitFor('the tables route', async () => /#\/tables/u.test(await cmd('GET', '/url')))
}

before(async () => {
  if (skip) return
  const created = await wd('POST', '/session', {
    capabilities: { alwaysMatch: { 'tauri:options': { application: BINARY } } },
  })
  session = created.sessionId
})

after(async () => {
  if (session) await wd('DELETE', `/session/${session}`).catch(() => {})
})

// ── The run ─────────────────────────────────────────────────────

test('the manager logs in with the PIN', { skip }, async () => {
  await waitFind('.user-btn', MANAGER.name)
  await loggedIn()
})

test('a prepaid platform order is pulled, accepted and signed N', { skip }, async () => {
  const id = await inject('deliveroo_prepaid')
  await pull()
  const card = await waitFind('.column-new .card', '24,00')
  assert.equal(await text(await inCard(card, '[data-testid="pay-badge"]')), 'Payée')
  await click(await inCard(card, '.btn-primary', 'Accepter'))
  await waitFor('the order in the kitchen', () => cardOf('kitchen', '24,00'))

  const [sale] = await waitFor('the signed sale', () => {
    const e = eventsOf(id)
    return e.length === 1 && e
  })
  assert.equal(sale.event_type, 'N')
  assert.ok(sale.short_signature, 'signed by the FDM')
  assert.deepEqual(costCenter(sale), { type: 'PLATFORM', reference: id })
  assert.ok(paymentTypes(sale).length > 0 && paymentTypes(sale).every((t) => t === 'APP'))
  await waitFor('PATCH accepted', async () => (await seen(id)).statuses.includes('accepted'))
})

test(
  'an unpaid webshop order is accepted (P), then cashed in at handover (N)',
  { skip },
  async () => {
    const id = await inject('webshop_cash_collection')
    await pull()
    const card = await waitFind('.column-new .card', '14,90')
    assert.equal(await text(await inCard(card, '[data-testid="pay-badge"]')), 'À encaisser')
    await click(await inCard(card, '.btn-primary', 'Accepter'))
    const [order] = await waitFor('the P', () => {
      const e = eventsOf(id)
      return e.length === 1 && e
    })
    assert.equal(order.event_type, 'P')
    assert.deepEqual(costCenter(order), { type: 'WEBSHOP', reference: id })
    await waitFor('PATCH accepted', async () => (await seen(id)).statuses.includes('accepted'))

    // Through the kitchen to the counter: one tap a stage, each tap
    // seen on the card before the next one.
    const primary = (column, label) =>
      waitFor(`"${label}" on the card in ${column}`, async () => {
        const found = await cardOf(column, '14,90')
        return found && (await inCard(found, '.btn-primary:not([disabled])', label))
      })
    await click(await primary('kitchen', 'Commencer'))
    // In preparation: still in the kitchen column, the next action shows.
    await click(await primary('kitchen', 'Prête'))
    await waitFor('the card to leave the kitchen', async () => !(await cardOf('kitchen', '14,90')))
    const cash = await primary('ready', 'Encaisser espèces')
    await waitFor('PATCH awaiting_collection', async () =>
      (await seen(id)).statuses.includes('awaiting_collection'),
    )
    const stages = (await seen(id)).statuses.filter((s) =>
      ['accepted', 'in_preparation', 'awaiting_collection'].includes(s),
    )
    assert.deepEqual(stages, ['accepted', 'in_preparation', 'awaiting_collection'])
    await click(cash)
    // The checkout opens on cash, for the exact amount.
    await waitFind('.cash-btn.active')
    await tap('.validate-btn')
    await tap('[data-testid="done-finish"]')
    const [, sold] = await waitFor('the sale', () => {
      const e = eventsOf(id)
      return e.length === 2 && e
    })
    assert.equal(sold.event_type, 'N')
    assert.ok(sold.short_signature)
    // The N closes the P: the same cost center.
    assert.deepEqual(costCenter(sold), costCenter(order))
    assert.deepEqual(paymentTypes(sold), ['CASH'])
    await waitFor('PATCH completed', async () => (await seen(id)).statuses.includes('completed'))
    // The acknowledgement of the pull, then one push a stage, in order.
    assert.deepEqual((await seen(id)).statuses, [
      'received',
      'accepted',
      'in_preparation',
      'awaiting_collection',
      'completed',
    ])
  },
)

test('a rejected order carries its reason and is never signed', { skip }, async () => {
  // On its own: the session is opened here when no earlier step did.
  await loggedIn()
  const id = await inject('ubereats_prepaid')
  const signedBefore = await lastSign()
  await pull()
  const card = await waitFind('.column-new .card', '16,90')
  await click(await inCard(card, '[data-testid="reject-button"]'))
  await tap('[data-testid="reject-reason-too_busy"]')
  await tap('[data-testid="reject-confirm"]')
  const patch = await waitFor('PATCH rejected', async () =>
    (await seen(id)).patches.find((p) => p.status === 'rejected'),
  )
  assert.equal(patch.reason, 'too_busy')
  // The acknowledgement the pull queued, then the rejection: never an
  // acceptance.
  assert.deepEqual((await seen(id)).statuses, ['received', 'rejected'])
  const rows = sql(
    `SELECT p_event_id, n_event_id, refund_event_id FROM webshop_orders
      WHERE hubrise_order_id = '${id}'`,
  )
  assert.deepEqual(rows, [{ p_event_id: null, n_event_id: null, refund_event_id: null }])
  assert.deepEqual(eventsOf(id), [])
  assert.equal(await lastSign(), signedBefore, 'no FDM signature for a rejected order')
})

test('the manager syncs the menu: PUT /catalog', { skip }, async () => {
  const exported = (await mock('GET', '/catalog')).count
  await go('/settings')
  await tap('[data-testid="menu-sync-now"]', 'Synchroniser le menu')
  // The press that makes the baseline says so; a later one counts what went.
  await waitFor('the menu sync toast', async () => {
    for (const label of ['Première synchronisation faite', 'Menu synchronisé']) {
      const id = await find('.toast', label)
      if (id) return id
    }
    return null
  })
  const catalog = await mock('GET', '/catalog')
  // The first export is the baseline PUT; once pili-api holds a baseline the
  // export is a sync (push then pull) and sends no second PUT.
  if (exported === 0) assert.equal(catalog.count, 1)
  else assert.ok([exported, exported + 1].includes(catalog.count), `count ${catalog.count}`)
  assert.ok(
    JSON.stringify(catalog.last).includes('MAKI-SAUMON-12'),
    `the seeded products are in the export: ${JSON.stringify(catalog.last).slice(0, 300)}`,
  )
})

test('a product marked sold out reaches PUT /inventory', { skip }, async () => {
  await loggedIn()
  await go('/tables')
  await tap('.new-takeaway-btn', 'À emporter')
  await tap('[data-testid="soldout-mode"]')
  const item = await waitFind('.item-btn', 'Coca-Cola')
  const sentBefore = (await mock('GET', '/inventory')).count
  await click(item)
  await tap('[data-testid="soldout-choice-day"]')
  // From the Favourites tab (the best sellers) a sold-out product leaves
  // the tab, so the count of the sold-out list is what shows it.
  await waitFind('[data-testid="soldout-list-button"]', 'Produits épuisés (1)')
  // A new PUT, sent after the tap.
  const inventory = await waitFor('a new PUT /inventory', async () => {
    const all = await mock('GET', '/inventory')
    return all.count > sentBefore && all.last
  })
  assert.equal(inventory.items.length, 1, JSON.stringify(inventory))
  const [entry] = inventory.items
  assert.equal(entry.key, 'COCA-33')
  assert.equal(entry.available, false)
  // Sold out for the business day: until the end of the day.
  assert.ok(entry.until && Date.parse(entry.until) > Date.now(), JSON.stringify(entry))
})
