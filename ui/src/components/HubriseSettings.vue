<script setup lang="ts">
// Online orders panel for Settings, shown while the integration is
// switched on (stores/integrations.ts). The orders come through
// pili-api (pos.json section `pili_api`, set up by the installer): the
// POS never talks to HubRise itself. The menu stays the POS's own; a
// manager sends it to pili-api with "Exporter le catalogue".
import { computed, onMounted, ref } from 'vue'
import * as ipc from '../api/ipc'
import type { CatalogExportOutcome, HubriseChannel, OnlineOrdersStatus } from '../api/ipc'
import { useAuthStore } from '../stores/auth'
import { useToastStore } from '../stores/toast'
import { formatDayTime, formatTimestamp } from '../utils/datetime'
import { useI18n } from '../i18n'
import { useWebshopOrdersStore } from '../stores/webshopOrders'
import { describeError } from '../utils/errorMessages'
import { CODE_SYMBOLS } from '../utils/keypadSymbols'
import KeypadField from './KeypadField.vue'
const { t } = useI18n()
// Pending count kept live by the header's "En ligne" button.
const webshop = useWebshopOrdersStore()
const auth = useAuthStore()
const toast = useToastStore()

const status = ref<OnlineOrdersStatus | null>(null)
const error = ref<string | null>(null)
const pulling = ref(false)
const exporting = ref(false)
const lastExport = ref<CatalogExportOutcome | null>(null)
const channels = ref<HubriseChannel[]>([])
const newChannel = ref('')

/** Red, amber or green, as the header light. */
const linkState = computed(() => {
  const s = status.value
  if (!s || !s.configured) return 'off'
  if (s.auth_error || s.outbox.parked > 0 || s.failed_orders > 0) return 'err'
  if (
    s.sync.last_error !== null ||
    s.stale_orders > 0 ||
    (s.outbox.pending > 0 && s.outbox_error !== null)
  ) {
    return 'warn'
  }
  return 'ok'
})

const lastPull = computed(() => {
  const at = status.value?.sync.last_ok_at
  return at ? formatTimestamp(at, formatDayTime) : t('online_orders_never')
})

const lastExportAt = computed(() => {
  const at = status.value?.sync.catalog_exported_at
  return at ? formatTimestamp(at, formatDayTime) : t('online_orders_never')
})

async function loadStatus() {
  try {
    status.value = await ipc.onlineOrdersStatus()
  } catch (e) {
    error.value = describeError(e)
    return
  }
  if (status.value.configured && auth.isManager) await loadChannels()
}

async function pullNow() {
  pulling.value = true
  error.value = null
  try {
    const read = await ipc.pullOnlineOrders()
    toast.show(t('online_orders_pulled', { count: read }), 'success')
    await webshop.fetchOrders()
  } catch (e) {
    error.value = describeError(e)
  } finally {
    pulling.value = false
    await loadStatus()
  }
}

async function exportCatalog() {
  exporting.value = true
  error.value = null
  lastExport.value = null
  try {
    const outcome = await ipc.exportCatalog()
    lastExport.value = outcome
    toast.show(
      t('catalog_export_done', { products: outcome.products, categories: outcome.categories }),
      outcome.issue_count > 0 ? 'error' : 'success',
    )
  } catch (e) {
    error.value = describeError(e)
  } finally {
    exporting.value = false
    await loadStatus()
  }
}

async function loadChannels() {
  try {
    channels.value = await ipc.hubriseListChannels()
  } catch (e) {
    error.value = describeError(e)
  }
}

async function saveChannel(channel: HubriseChannel) {
  error.value = null
  try {
    const released = await ipc.hubriseSetChannel(channel)
    toast.show(t('hubrise_channel_saved', { count: released }), 'success')
    await webshop.fetchOrders()
  } catch (e) {
    error.value = describeError(e)
  }
  await loadChannels()
}

async function addChannel() {
  const name = newChannel.value.trim()
  if (!name) return
  await saveChannel({
    channel: name,
    kind: 'platform',
    payment_type: 'APP',
    charge_policy: 'exclude',
  })
  newChannel.value = ''
}

/** The same channel with one setting changed; a platform pays APP, a webshop ONLINE. */
function withChange(c: HubriseChannel, field: keyof HubriseChannel, value: string): HubriseChannel {
  const next = { ...c, [field]: value } as HubriseChannel
  if (field === 'kind') next.payment_type = value === 'webshop' ? 'ONLINE' : 'APP'
  return next
}

onMounted(loadStatus)
</script>

<template>
  <!-- Online orders panel. The parent passes the panel classes
       (background, border, padding, grow); the layout is set here. -->
  <section class="hubrise-section" data-testid="online-orders-panel">
    <h2>{{ t('online_orders_title') }}</h2>
    <div class="pills">
      <span class="pill" :class="`status-${linkState}`" data-testid="online-orders-link">
        <span class="dot"></span
        >{{
          linkState === 'off'
            ? t('online_orders_not_set_up')
            : linkState === 'ok'
              ? t('online_orders_link_ok')
              : t('online_orders_link_problem')
        }}
      </span>
      <span
        v-if="status?.configured"
        class="pill"
        :class="{ 'status-warn': webshop.pendingCount > 0 }"
      >
        <span class="dot"></span
        >{{ t('settings_hubrise_pending', { count: webshop.pendingCount }) }}
      </span>
    </div>

    <p v-if="status && !status.configured" class="hubrise-help" data-testid="online-orders-help">
      {{ t('online_orders_setup_help') }}
    </p>

    <template v-if="status?.configured">
      <div class="info-rows">
        <div class="info-row">
          <span>{{ t('online_orders_last_pull') }}</span
          ><span class="info-value" data-testid="online-orders-last-pull">{{ lastPull }}</span>
        </div>
      </div>
      <p v-if="status.auth_error" class="banner banner-err">{{ t('online_orders_auth') }}</p>
      <p v-else-if="status.sync.last_error" class="banner">
        {{ t('online_orders_pull_failed') }}
        <span class="mono"> · {{ status.sync.last_error }}</span>
      </p>
      <p v-if="status.outbox.parked > 0" class="banner banner-err">
        {{ t('hubrise_health_parked', { count: status.outbox.parked }) }}
      </p>
      <p v-if="status.outbox.pending > 0 && status.outbox_error" class="banner">
        {{ t('hubrise_health_outbox', { count: status.outbox.pending }) }}
      </p>
      <p v-if="status.failed_orders > 0" class="banner banner-err">
        {{ t('online_orders_failed', { count: status.failed_orders }) }}
      </p>
      <button
        class="action-btn"
        :disabled="pulling"
        data-testid="online-orders-pull"
        @click="pullNow"
      >
        {{ t('online_orders_pull') }}
      </button>

      <!-- Catalog: sent by hand only, the menu stays the POS's own -->
      <template v-if="auth.isManager">
        <div class="section-label">{{ t('catalog_export_title') }}</div>
        <p class="hubrise-help">{{ t('catalog_export_help') }}</p>
        <div class="info-row">
          <span>{{ t('catalog_export_last') }}</span
          ><span class="info-value" data-testid="catalog-exported-at">{{ lastExportAt }}</span>
        </div>
        <p
          v-if="status.sync.catalog_export_error"
          class="banner banner-err"
          data-testid="catalog-export-error"
        >
          {{ t('catalog_export_failed') }}
          <span class="mono"> · {{ status.sync.catalog_export_error }}</span>
        </p>
        <div
          v-if="lastExport && lastExport.issue_count > 0"
          class="banner"
          data-testid="catalog-export-issues"
        >
          {{ t('catalog_export_issues', { count: lastExport.issue_count }) }}
          <ul class="issues">
            <li v-for="(issue, i) in lastExport.issues" :key="i">
              {{ issue.message }}<span v-if="issue.key" class="mono"> · {{ issue.key }}</span>
            </li>
          </ul>
        </div>
        <button
          class="action-btn"
          :disabled="exporting"
          data-testid="catalog-export"
          @click="exportCatalog"
        >
          {{ t('catalog_export_action') }}
        </button>
      </template>

      <!-- Channels: how each one is signed -->
      <template v-if="auth.isManager">
        <div class="section-label">{{ t('hubrise_channels_title') }}</div>
        <ul class="channels" data-testid="channels">
          <li v-for="c in channels" :key="c.channel" class="channel">
            <span class="mono channel-name">{{ c.channel }}</span>
            <select
              class="field select"
              :value="c.kind"
              @change="
                saveChannel(withChange(c, 'kind', ($event.target as HTMLSelectElement).value))
              "
            >
              <option value="platform">{{ t('hubrise_channel_platform') }} · APP</option>
              <option value="webshop">{{ t('hubrise_channel_webshop') }} · ONLINE</option>
            </select>
            <select
              class="field select"
              :value="c.charge_policy"
              @change="
                saveChannel(
                  withChange(c, 'charge_policy', ($event.target as HTMLSelectElement).value),
                )
              "
            >
              <option value="include">{{ t('hubrise_channel_charges_include') }}</option>
              <option value="exclude">{{ t('hubrise_channel_charges_exclude') }}</option>
            </select>
          </li>
        </ul>
        <div class="code-row">
          <KeypadField
            v-model="newChannel"
            class="field"
            :title="t('hubrise_channel_name')"
            :placeholder="t('hubrise_channel_name')"
            :max-len="40"
            space
            case-toggle
            :symbols="CODE_SYMBOLS"
            data-testid="hubrise-channel-name"
          />
          <button class="action-btn" :disabled="!newChannel.trim()" @click="addChannel">
            {{ t('hubrise_channel_add') }}
          </button>
        </div>
      </template>
    </template>

    <p v-if="error" class="add-error">{{ error }}</p>
  </section>
</template>

<style scoped>
.hubrise-section {
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.hubrise-section h2 {
  font-size: 28px;
  font-weight: var(--font-weight-heavy);
  line-height: 1.2;
}
.hubrise-help {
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
  height: 36px;
  padding: 0 14px;
  border-radius: 18px;
  border: 1px solid var(--border);
  font-family: var(--font-mono);
  font-size: 14px;
  font-weight: var(--font-weight-bold);
  color: var(--text-secondary);
}
.pill .dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: currentColor;
}
.status-ok {
  color: var(--accent-success);
}
.status-err {
  color: var(--accent-danger);
}
.status-off {
  color: var(--text-secondary);
}
.status-warn {
  color: var(--accent-warning);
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
  flex-shrink: 0;
}
.info-value {
  font-family: var(--font-mono);
  text-align: right;
  overflow-wrap: anywhere;
}

.code-row {
  display: flex;
  gap: 8px;
}
.field {
  flex: 1;
  min-width: 0;
  height: 56px;
  padding: 0 16px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border);
  background: transparent;
  color: var(--text-primary);
  font-family: var(--font-mono);
  font-size: 16px;
}
.field::placeholder {
  color: var(--text-secondary);
  font-family: var(--font-family);
}
.action-btn {
  min-height: 56px;
  padding: 0 20px;
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-size: 16px;
  font-weight: var(--font-weight-bold);
  transition: transform var(--tap-duration) ease;
}
.action-btn:active {
  transform: scale(var(--tap-scale));
}
.action-btn:disabled {
  opacity: 0.5;
}
.add-error {
  color: var(--accent-danger);
  font-size: 15px;
}
.mono {
  font-family: var(--font-mono);
}
.banner {
  padding: 12px 14px;
  border-radius: var(--radius-sm);
  font-size: 15px;
  background: color-mix(in srgb, var(--accent-warning) 18%, transparent);
}
.banner-err {
  background: color-mix(in srgb, var(--accent-danger) 15%, transparent);
}
.issues {
  margin: 6px 0 0;
  padding-left: 18px;
}
.channels {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.channel {
  display: grid;
  grid-template-columns: 1fr auto auto;
  gap: 8px;
  align-items: center;
}
.channel-name {
  overflow-wrap: anywhere;
}
.select {
  flex: none;
  min-width: 180px;
}
</style>
