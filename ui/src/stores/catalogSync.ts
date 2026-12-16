import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import * as ipc from '../api/ipc'

/** What the menu sync panel says, in one word (each has its text in i18n-settings.ts). */
export type SyncState = 'off' | 'auth' | 'offline' | 'held' | 'error' | 'first' | 'pending' | 'ok'

/** The panel's state from the engine's status (catalog_sync_status). */
export function syncStateOf(s: ipc.CatalogSyncStatus | null): SyncState {
  if (!s || !s.configured) return 'off'
  if (s.error === 'hubrise_not_connected') return 'auth'
  if (s.error === 'hubrise_unreachable') return 'offline'
  if (s.error === 'catalog_sync_held') return 'held'
  if (s.error !== null) return 'error'
  if (s.baseline !== 'done') return 'first'
  if (s.pending > 0) return 'pending'
  return 'ok'
}

/** How often the panel reads the status again while it is shown (the worker's pace). */
export const STATUS_REFRESH_MS = 30_000

/** The coded error a status or an outcome carries, for describeError (null when none). */
export function codedError(e: { error: string | null; error_detail: string | null }) {
  if (e.error === null) return null
  if (e.error_detail === null) return e.error
  return `${e.error}|detail=${e.error_detail.replaceAll('|', '/')}`
}

/** The result toast of a pass: its i18n key, its values and its kind. What did not take comes
 * first, then the first sync, then the publish this press asked for (pili-api step 6b). */
export function outcomeToast(o: ipc.CatalogSyncOutcome): {
  key: string
  vars: Record<string, number>
  kind: 'success' | 'error'
} {
  const refused = o.invalid + o.rejected
  if (refused > 0) return { key: 'menu_sync_done_refused', vars: { count: refused }, kind: 'error' }
  if (o.first_sync_done) return { key: 'menu_sync_first_done', vars: {}, kind: 'success' }
  if (o.publish_skipped === 'incomplete') {
    return { key: 'menu_sync_publish_skipped_incomplete', vars: {}, kind: 'error' }
  }
  if (o.publish !== null && o.publish.state !== 'sending' && o.publish.state !== 'failed') {
    return { key: 'menu_sync_publish_asked', vars: {}, kind: 'success' }
  }
  return { key: 'menu_sync_done', vars: { sent: o.sent, received: o.received }, kind: 'success' }
}

/**
 * The two-way menu sync with pili-api (contract v1.1, step 4): the panel's status and the
 * manager's "Synchroniser le menu". Independent of the online orders switch: the panel shows
 * whenever the installation has a `pili_api` section.
 */
export const useCatalogSyncStore = defineStore('catalogSync', () => {
  const status = ref<ipc.CatalogSyncStatus | null>(null)
  const syncing = ref(false)
  const lastOutcome = ref<ipc.CatalogSyncOutcome | null>(null)
  /** The status could not be read (a raw error for describeError). */
  const loadError = ref<unknown>(null)

  const configured = computed(() => status.value?.configured ?? false)
  const state = computed(() => syncStateOf(status.value))

  async function load() {
    try {
      status.value = await ipc.catalogSyncStatus()
      loadError.value = null
    } catch (e) {
      loadError.value = e
    }
  }

  /** One pass now; the status is read again afterwards, also after a failure. A second press
   * while a pass runs does nothing. Throws the engine's refusal (token, configuration). */
  async function syncNow(): Promise<ipc.CatalogSyncOutcome | null> {
    if (syncing.value) return null
    syncing.value = true
    try {
      const outcome = await ipc.syncCatalogNow()
      lastOutcome.value = outcome
      return outcome
    } finally {
      syncing.value = false
      await load()
    }
  }

  return { status, syncing, lastOutcome, loadError, configured, state, load, syncNow }
})
