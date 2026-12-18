import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vite-plus/test'
import type { CatalogSyncOutcome, CatalogSyncStatus } from '../api/ipc'

const ipcMock = vi.hoisted(() => ({
  catalogSyncStatus: vi.fn(),
  syncCatalogNow: vi.fn(),
}))
vi.mock('../api/ipc', () => ipcMock)

import { codedError, outcomeToast, syncStateOf, useCatalogSyncStore } from './catalogSync'

function status(over: Partial<CatalogSyncStatus> = {}): CatalogSyncStatus {
  return {
    configured: true,
    baseline: 'done',
    pending: 0,
    last_sync_at: '2026-12-12 10:00:00',
    error: null,
    error_detail: null,
    held: 0,
    rejected: 0,
    refused: [],
    waiting_link: 0,
    waiting_keys: [],
    publish: null,
    ...over,
  }
}

function outcome(over: Partial<CatalogSyncOutcome> = {}): CatalogSyncOutcome {
  return {
    baseline_sent: false,
    sent: 2,
    applied_remote: 2,
    superseded: 0,
    invalid: 0,
    received: 1,
    applied_local: 1,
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
    ...over,
  }
}

describe('syncStateOf', () => {
  it('reads off without a status or a pili_api section', () => {
    expect(syncStateOf(null)).toBe('off')
    expect(syncStateOf(status({ configured: false, pending: 3 }))).toBe('off')
  })
  it('puts a refused token before anything else', () => {
    expect(syncStateOf(status({ error: 'hubrise_not_connected', pending: 2 }))).toBe('auth')
  })
  it('reads an unreachable server as offline, pending changes or not', () => {
    expect(syncStateOf(status({ error: 'hubrise_unreachable', pending: 3 }))).toBe('offline')
    expect(syncStateOf(status({ error: 'hubrise_unreachable' }))).toBe('offline')
  })
  it('tells a held sync from a refused or failed one', () => {
    expect(syncStateOf(status({ error: 'catalog_sync_held', pending: 1 }))).toBe('held')
    expect(syncStateOf(status({ error: 'catalog_sync_refused' }))).toBe('error')
    expect(syncStateOf(status({ error: 'catalog_sync_failed' }))).toBe('error')
  })
  it('says the first sync is to do, then what waits, then up to date', () => {
    expect(syncStateOf(status({ baseline: 'none' }))).toBe('first')
    expect(syncStateOf(status({ baseline: 'pending_pull', pending: 1 }))).toBe('first')
    expect(syncStateOf(status({ pending: 3 }))).toBe('pending')
    expect(syncStateOf(status())).toBe('ok')
  })
})

describe('codedError and outcomeToast', () => {
  it('builds the coded error describeError translates', () => {
    expect(codedError({ error: null, error_detail: 'x' })).toBeNull()
    expect(codedError({ error: 'hubrise_not_connected', error_detail: null })).toBe(
      'hubrise_not_connected',
    )
    expect(codedError({ error: 'hubrise_unreachable', error_detail: 'HTTP 503|busy' })).toBe(
      'hubrise_unreachable|detail=HTTP 503/busy',
    )
  })
  it('counts what went and came, or what did not take', () => {
    expect(outcomeToast(outcome())).toEqual({
      key: 'menu_sync_done',
      vars: { sent: 2, received: 1 },
      kind: 'success',
    })
    expect(outcomeToast(outcome({ invalid: 1, rejected: 2 }))).toEqual({
      key: 'menu_sync_done_refused',
      vars: { count: 3 },
      kind: 'error',
    })
  })
  it('says a publish was asked for, or why not', () => {
    const publish = {
      request_id: 'r1',
      requested_by: 'Marie',
      requested_at: '2026-12-12 10:00:00',
      state: 'queued' as const,
      reason: null,
      publish_id: 'p1',
      changes_version: 4,
      published_at: null,
      error: null,
      error_code: null,
      checked_at: null,
    }
    expect(outcomeToast(outcome({ publish })).key).toBe('menu_sync_publish_asked')
    expect(outcomeToast(outcome({ publish: { ...publish, state: 'sending' } })).key).toBe(
      'menu_sync_done',
    )
    expect(outcomeToast(outcome({ publish_skipped: 'incomplete' }))).toEqual({
      key: 'menu_sync_publish_skipped_incomplete',
      vars: {},
      kind: 'error',
    })
  })
  it('says once that the first sync is done', () => {
    expect(
      outcomeToast(outcome({ first_sync_done: true, snapshot_applied: true, sent: 0 })),
    ).toEqual({ key: 'menu_sync_first_done', vars: {}, kind: 'success' })
    // What did not take comes first.
    expect(outcomeToast(outcome({ first_sync_done: true, rejected: 1 })).key).toBe(
      'menu_sync_done_refused',
    )
  })
})

describe('useCatalogSyncStore', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    ipcMock.catalogSyncStatus.mockReset()
    ipcMock.syncCatalogNow.mockReset()
  })

  it('loads the status and keeps a failure apart', async () => {
    const store = useCatalogSyncStore()
    ipcMock.catalogSyncStatus.mockResolvedValueOnce(status({ pending: 2 }))
    await store.load()
    expect(store.configured).toBe(true)
    expect(store.state).toBe('pending')
    ipcMock.catalogSyncStatus.mockRejectedValueOnce('internal_error')
    await store.load()
    expect(store.loadError).toBe('internal_error')
    expect(store.state).toBe('pending')
  })

  it('syncs once at a time and reads the status again afterwards', async () => {
    const store = useCatalogSyncStore()
    let release: (o: CatalogSyncOutcome) => void = () => {}
    ipcMock.syncCatalogNow.mockReturnValueOnce(
      new Promise<CatalogSyncOutcome>((r) => {
        release = r
      }),
    )
    ipcMock.catalogSyncStatus.mockResolvedValue(status())
    const first = store.syncNow()
    expect(store.syncing).toBe(true)
    expect(await store.syncNow()).toBeNull()
    release(outcome())
    expect(await first).toEqual(outcome())
    expect(store.syncing).toBe(false)
    expect(store.lastOutcome).toEqual(outcome())
    expect(ipcMock.syncCatalogNow).toHaveBeenCalledTimes(1)
    expect(ipcMock.catalogSyncStatus).toHaveBeenCalledTimes(1)
  })

  it('reads the status again after a refusal and passes the refusal on', async () => {
    const store = useCatalogSyncStore()
    ipcMock.syncCatalogNow.mockRejectedValueOnce('hubrise_not_connected')
    ipcMock.catalogSyncStatus.mockResolvedValue(status({ error: 'hubrise_not_connected' }))
    await expect(store.syncNow()).rejects.toBe('hubrise_not_connected')
    expect(store.syncing).toBe(false)
    expect(store.state).toBe('auth')
  })
})
