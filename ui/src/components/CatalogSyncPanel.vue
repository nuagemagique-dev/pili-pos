<script setup lang="ts">
// Menu sync panel for Settings (catalog sync step 4, managers): the menu is edited here and in
// the Pili dashboard, each side gets the other's changes every 30 s. Shown whenever the
// installation has a `pili_api` section, online orders switched on or off. One button,
// "Synchroniser le menu" (sync_catalog_now), and the latest changes that did not take. While the
// status is not read yet the panel shows a loading row, when it cannot be read its error with a
// retry: it never just disappears. It reads the status again every 30 s while it is shown.
// pili-api step 6b: the till changes waiting for a manual link in the dashboard (held, they go
// by themselves once linked) and the state of the last publish the button asked for.
import { computed, onMounted, onUnmounted, watch } from 'vue'
import type { RefusedCatalogChange } from '../api/ipc'
import { hasMessage, useI18n } from '../i18n'
import {
  STATUS_REFRESH_MS,
  codedError,
  outcomeToast,
  useCatalogSyncStore,
} from '../stores/catalogSync'
import { useMenuStore } from '../stores/menu'
import { useToastStore } from '../stores/toast'
import { formatDayTime, formatTimestamp } from '../utils/datetime'
import { describeError } from '../utils/errorMessages'
import { formatPrice } from '../utils/format'

const { t } = useI18n()
const sync = useCatalogSyncStore()
const menu = useMenuStore()
const toast = useToastStore()

/** Shown until the status says this installation has no `pili_api` section. */
const shown = computed(() => sync.status === null || sync.configured)

const stateText = computed(() => {
  const s = sync.status
  switch (sync.state) {
    case 'auth':
      return t('menu_sync_state_auth')
    case 'offline':
      return t('menu_sync_state_offline')
    case 'held':
      return t('menu_sync_state_held')
    case 'error':
      return t('menu_sync_state_error')
    case 'first':
      return t('menu_sync_state_first')
    case 'pending':
      return t('menu_sync_state_pending', { count: s?.pending ?? 0 })
    default:
      return t('menu_sync_state_ok')
  }
})

/** Green, amber or red, as the other panels' pills. */
const tone = computed(() => {
  if (sync.state === 'auth' || sync.state === 'error') return 'err'
  if (sync.state === 'ok') return 'ok'
  return 'warn'
})

const lastSync = computed(() => {
  const at = sync.status?.last_sync_at
  return at ? formatTimestamp(at, formatDayTime) : t('menu_sync_never')
})

/** The text of a menu sync error: the network one in the menu's own words. */
function syncErrorText(e: { error: string | null; error_detail: string | null }): string | null {
  if (e.error === 'hubrise_unreachable') {
    return t('menu_sync_unreachable', { detail: e.error_detail ?? '' })
  }
  const coded = codedError(e)
  return coded ? describeError(coded) : null
}

const errorText = computed(() => (sync.status ? syncErrorText(sync.status) : null))

const loadErrorText = computed(() =>
  sync.loadError === null ? null : describeError(sync.loadError),
)

function langLabel(lang: string): string {
  const key = `menu_ed_lang_${lang}`
  return hasMessage(key) ? t(key) : lang
}

function fieldLabel(c: RefusedCatalogChange): string {
  if (c.field === '_create') return t('menu_sync_field_create')
  if (c.field.startsWith('names.')) {
    return t('menu_sync_field_names', { lang: langLabel(c.field.slice('names.'.length)) })
  }
  const key = `menu_sync_field_${c.field}`
  return hasMessage(key) ? t(key) : c.field
}

function allergenName(code: string): string {
  const key = `allergen_${code}`
  return hasMessage(key) ? t(key) : code
}

/** A declared allergen list as names: "Contient : Poissons, Soja · Traces possibles : Sésame". */
function allergensText(v: unknown): string {
  if (v === null || typeof v !== 'object') return '—'
  const list = v as { contains?: unknown; may_contain?: unknown }
  const names = (x: unknown) =>
    Array.isArray(x) ? x.filter((c): c is string => typeof c === 'string').map(allergenName) : []
  const contains = names(list.contains)
  const traces = names(list.may_contain)
  if (contains.length === 0 && traces.length === 0) return t('allergens_none')
  const parts: string[] = []
  if (contains.length > 0) parts.push(`${t('allergens_contains')} : ${contains.join(', ')}`)
  if (traces.length > 0) parts.push(`${t('allergens_traces')} : ${traces.join(', ')}`)
  return parts.join(' · ')
}

function valueText(c: RefusedCatalogChange): string | null {
  if (c.value === null) return null
  try {
    const v: unknown = JSON.parse(c.value)
    if (c.field === 'allergens') return allergensText(v)
    if (c.field === 'price_cents' && typeof v === 'number') return formatPrice(v)
    if (typeof v === 'boolean') return v ? t('menu_sync_yes') : t('menu_sync_no')
    if (typeof v === 'string') return v
    if (v === null) return '—'
    return c.value
  } catch {
    return c.value
  }
}

function atText(c: RefusedCatalogChange): string | null {
  return c.at ? formatTimestamp(c.at, formatDayTime) : null
}

function nameOf(c: RefusedCatalogChange): string {
  return c.name ?? `${t(`menu_sync_entity_${c.entity}`)} · ${c.key}`
}

/** The last publish request in plain words. */
const publishText = computed(() => {
  const p = sync.status?.publish
  if (!p) return t('menu_sync_publish_none')
  const why = p.reason ?? p.error ?? '—'
  switch (p.state) {
    case 'sending':
      return t('menu_sync_publish_sending')
    case 'held':
      return t('menu_sync_publish_held', { reason: why })
    case 'published':
      return t('menu_sync_publish_published', {
        at: p.published_at ? formatTimestamp(p.published_at, formatDayTime) : '—',
      })
    case 'failed':
      return t('menu_sync_publish_failed', { reason: why })
    default:
      return t('menu_sync_publish_queued')
  }
})

const publishTone = computed(() => {
  const state = sync.status?.publish?.state
  if (state === 'published') return 'ok'
  if (state === 'failed') return 'err'
  return 'warn'
})

const publishBy = computed(() => {
  const p = sync.status?.publish
  return p
    ? t('menu_sync_publish_by', {
        name: p.requested_by,
        at: formatTimestamp(p.requested_at, formatDayTime),
      })
    : null
})

async function syncNow() {
  try {
    const outcome = await sync.syncNow()
    if (!outcome) return
    const text = syncErrorText(outcome)
    if (text) {
      toast.show(text, 'error', 6000)
      return
    }
    const { key, vars, kind } = outcomeToast(outcome)
    toast.show(t(key, vars), kind, 4000)
  } catch (e) {
    toast.show(describeError(e), 'error', 6000)
  }
}

let refresh: ReturnType<typeof setInterval> | null = null
onMounted(() => {
  void sync.load()
  refresh = setInterval(() => void sync.load(), STATUS_REFRESH_MS)
})
onUnmounted(() => {
  if (refresh !== null) clearInterval(refresh)
  refresh = null
})
// A pass of the worker that changed the menu: the state moved too.
watch(
  () => menu.remoteChanges,
  () => void sync.load(),
)
</script>

<template>
  <section v-if="shown" class="menu-sync" data-testid="menu-sync-panel">
    <h2>{{ t('menu_sync_title') }}</h2>
    <p class="help">{{ t('menu_sync_help') }}</p>

    <div
      v-if="loadErrorText"
      class="banner banner-err load-error"
      data-testid="menu-sync-load-error"
    >
      <span>{{ t('menu_sync_load_failed') }} {{ loadErrorText }}</span>
      <button class="retry-btn" data-testid="menu-sync-retry" @click="sync.load()">
        {{ t('menu_sync_retry') }}
      </button>
    </div>

    <p
      v-if="sync.status === null && !loadErrorText"
      class="loading"
      data-testid="menu-sync-loading"
    >
      <span class="spinner" aria-hidden="true"></span>{{ t('menu_sync_loading') }}
    </p>

    <template v-if="sync.status !== null">
      <div class="pills">
        <span class="pill" :class="`status-${tone}`" data-testid="menu-sync-state">
          <span class="dot"></span>{{ stateText }}
        </span>
        <span
          v-if="sync.state !== 'ok' && sync.state !== 'pending' && sync.status.pending > 0"
          class="pill status-warn"
          data-testid="menu-sync-pending"
        >
          <span class="dot"></span
          >{{ t('menu_sync_state_pending', { count: sync.status.pending }) }}
        </span>
      </div>

      <div class="info-row">
        <span>{{ t('menu_sync_last') }}</span
        ><span class="info-value" data-testid="menu-sync-last">{{ lastSync }}</span>
      </div>

      <p
        v-if="errorText"
        class="banner"
        :class="{ 'banner-err': tone === 'err' }"
        data-testid="menu-sync-error"
      >
        {{ errorText }}
      </p>
      <p v-if="sync.status.held > 0" class="banner" data-testid="menu-sync-held">
        {{ t('menu_sync_held', { count: sync.status.held }) }}
      </p>
      <p v-if="sync.status.rejected > 0" class="banner" data-testid="menu-sync-rejected">
        {{ t('menu_sync_rejected', { count: sync.status.rejected }) }}
      </p>

      <p v-if="sync.status.waiting_link > 0" class="banner" data-testid="menu-sync-waiting-link">
        {{ t('menu_sync_waiting_link', { count: sync.status.waiting_link }) }}
      </p>

      <button
        class="sync-btn"
        :disabled="sync.syncing"
        :aria-busy="sync.syncing"
        data-testid="menu-sync-now"
        @click="syncNow"
      >
        <span v-if="sync.syncing" class="spinner" aria-hidden="true"></span>
        {{ sync.syncing ? t('menu_sync_running') : t('menu_sync_action') }}
      </button>

      <template v-if="sync.status.baseline === 'done'">
        <div class="section-label">{{ t('menu_sync_publish_title') }}</div>
        <div class="publish" data-testid="menu-sync-publish">
          <span class="pill" :class="`status-${publishTone}`" data-testid="menu-sync-publish-state">
            <span class="dot"></span>{{ publishText }}
          </span>
          <span v-if="publishBy" class="publish-by" data-testid="menu-sync-publish-by">{{
            publishBy
          }}</span>
        </div>
      </template>

      <template v-if="sync.status.waiting_keys.length > 0">
        <div class="section-label">{{ t('menu_sync_waiting_keys_title') }}</div>
        <ul class="refused" data-testid="menu-sync-waiting-keys">
          <li
            v-for="w in sync.status.waiting_keys"
            :key="`${w.entity}:${w.key}`"
            class="refused-row"
          >
            <div class="refused-head">
              <span class="refused-name">{{
                w.name ?? `${t(`menu_sync_entity_${w.entity}`)} · ${w.key}`
              }}</span>
            </div>
            <div v-if="w.message" class="refused-why">{{ w.message }}</div>
          </li>
        </ul>
      </template>

      <template v-if="sync.status.refused.length > 0">
        <div class="section-label">{{ t('menu_sync_refused_title') }}</div>
        <ul class="refused" data-testid="menu-sync-refused">
          <li
            v-for="(c, i) in sync.status.refused"
            :key="i"
            class="refused-row"
            :data-testid="`menu-sync-refused-${i}`"
          >
            <div class="refused-head">
              <span class="refused-name">{{ nameOf(c) }}</span>
              <span class="origin">{{
                c.origin === 'pos' ? t('menu_sync_from_pos') : t('menu_sync_from_dashboard')
              }}</span>
            </div>
            <div class="refused-what">
              {{ fieldLabel(c)
              }}<span v-if="valueText(c) !== null" class="mono"> → {{ valueText(c) }}</span>
            </div>
            <div class="refused-why">
              {{ c.outcome === 'superseded' ? t('menu_sync_superseded') : t('menu_sync_invalid')
              }}<span v-if="c.reason" class="mono"> · {{ c.reason }}</span>
              <span v-if="atText(c)" class="refused-at" data-testid="menu-sync-refused-at">{{
                atText(c)
              }}</span>
            </div>
          </li>
        </ul>
      </template>
    </template>
  </section>
</template>

<style scoped>
.menu-sync {
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.menu-sync h2 {
  font-size: 28px;
  font-weight: var(--font-weight-heavy);
  line-height: 1.2;
}
.help {
  font-size: 16px;
  color: var(--text-secondary);
  text-wrap: pretty;
}
.section-label {
  font-family: var(--font-mono);
  font-size: 14px;
  font-weight: var(--font-weight-bold);
  color: var(--text-secondary);
  letter-spacing: 0.08em;
  text-transform: uppercase;
}
.pills {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
.pill {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-height: 36px;
  padding: 4px 14px;
  border-radius: 18px;
  border: 1px solid var(--border);
  font-family: var(--font-mono);
  font-size: 14px;
  font-weight: var(--font-weight-bold);
}
.pill .dot {
  width: 8px;
  height: 8px;
  flex-shrink: 0;
  border-radius: 50%;
  background: currentColor;
}
.status-ok {
  color: var(--accent-success);
}
.status-warn {
  color: var(--accent-warning);
}
.status-err {
  color: var(--accent-danger);
}
.info-row {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 16px;
  min-height: 48px;
  border-bottom: 1px solid var(--border);
  font-size: 16px;
}
.info-row span:first-child {
  color: var(--text-secondary);
}
.info-value {
  font-family: var(--font-mono);
}
.banner {
  padding: 12px 14px;
  border-radius: var(--radius-sm);
  font-size: 15px;
  background: color-mix(in srgb, var(--accent-warning) 18%, transparent);
  overflow-wrap: anywhere;
}
.banner-err {
  background: color-mix(in srgb, var(--accent-danger) 15%, transparent);
}
.sync-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 12px;
  min-height: 64px;
  padding: 0 24px;
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-size: 18px;
  font-weight: var(--font-weight-bold);
  transition: transform var(--tap-duration) ease;
}
.sync-btn:active {
  transform: scale(var(--tap-scale));
}
.sync-btn:disabled {
  opacity: 0.6;
}
.spinner {
  width: 24px;
  height: 24px;
  border: 3px solid var(--border);
  border-top-color: currentColor;
  border-radius: 50%;
  animation: menu-sync-spin 800ms linear infinite;
}
@keyframes menu-sync-spin {
  to {
    transform: rotate(360deg);
  }
}
.refused {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.refused-row {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border);
  font-size: 15px;
}
.refused-head {
  display: flex;
  justify-content: space-between;
  gap: 8px;
}
.refused-name {
  font-weight: var(--font-weight-bold);
  overflow-wrap: anywhere;
}
.origin {
  flex-shrink: 0;
  color: var(--text-secondary);
  font-size: 14px;
}
.refused-what,
.refused-why {
  overflow-wrap: anywhere;
}
.refused-why {
  color: var(--text-secondary);
}
.mono {
  font-family: var(--font-mono);
}
.refused-at {
  margin-left: 8px;
  font-family: var(--font-mono);
  font-size: 14px;
}
.publish {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.publish-by {
  color: var(--text-secondary);
  font-size: 14px;
}
.loading {
  display: flex;
  align-items: center;
  gap: 12px;
  min-height: 48px;
  color: var(--text-secondary);
  font-size: 16px;
}
.load-error {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  flex-wrap: wrap;
}
.retry-btn {
  min-height: 48px;
  padding: 0 20px;
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-size: 16px;
  font-weight: var(--font-weight-bold);
}
.retry-btn:active {
  transform: scale(var(--tap-scale));
}
</style>
