<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useIntegrationsStore } from '../stores/integrations'
import { useRouter } from 'vue-router'
import { useAuthStore } from '../stores/auth'
import { usePosStore } from '../stores/pos'
import { useFdmStore } from '../stores/fdm'
import { useBadgeStore } from '../stores/badge'
import { goAfterLogin } from '../utils/postLogin'
import { useToastStore } from '../stores/toast'
import type { User } from '../types'
import * as ipc from '../api/ipc'
import { useI18n } from '../i18n'
import { describeError, errorCode } from '../utils/errorMessages'
import { formatTimestamp, formatTime } from '../utils/datetime'
import PinDialog from '../components/PinDialog.vue'
import PiliLogo from '../components/PiliLogo.vue'
import { LANGUAGE_CHOICES, type AppLanguage } from '../utils/userLanguage'
import DeviceStatusSheet from '../components/DeviceStatusSheet.vue'
import { translateFdmError } from '../utils/fdmMessages'
import { stateWordKey, type DeviceStatus, type Light } from '../utils/deviceStatus'

const router = useRouter()
const integrations = useIntegrationsStore()
const auth = useAuthStore()
const pos = usePosStore()
const fdm = useFdmStore()
const toast = useToastStore()
const badge = useBadgeStore()
const { t } = useI18n()

const savedUsers = ref<User[]>([])
const shifts = ref<ipc.OpenShift[]>([])
const showNumpad = ref(false)
const insz = ref('')
const error = ref<string | null>(null)

// ── PIN panel state ────────────────────────────────────────────
const pinMode = ref(false)
const pinUser = ref<User | null>(null)
const pin = ref('')
const pinError = ref<string | null>(null)
// The PIN ends the selected employee's shift instead of logging in.
const endShiftMode = ref(false)

// A badge scan while this mode is on clocks its holder out (plan L5-D7).
watch(
  endShiftMode,
  (on) => {
    badge.endShiftMode = on
  },
  { immediate: true },
)
onUnmounted(() => {
  badge.endShiftMode = false
})

// A manager without a PIN chooses one before logging in
// (commands/auth.rs::do_login_with_new_pin).
const firstPinUser = ref<{ insz: string; name: string } | null>(null)

function nameOf(userInsz: string): string {
  return savedUsers.value.find((u) => u.insz === userInsz)?.name ?? userInsz
}

/** When the employee's open shift started, or null when off shift. */
function shiftStart(user: { insz: string }): string | null {
  return shifts.value.find((s) => s.userInsz === user.insz)?.startedAt ?? null
}

function openPinOverlay(user: User) {
  pinUser.value = user
  pinMode.value = true
  pin.value = ''
  pinError.value = null
  endShiftMode.value = false
}

// A manager's badge never opens a session by itself: it selects the
// manager and opens their PIN pad (plan L5-D6).
watch(
  () => badge.pinRequest,
  (req) => {
    if (!req) return
    badge.pinRequest = null
    error.value = null
    showNumpad.value = false
    const known = savedUsers.value.find((u) => u.insz === req.insz)
    if (known) void quickLogin(known)
    else
      openPinOverlay({ insz: req.insz, name: req.name, role: 'admin', active: true, has_pin: true })
  },
)

// A badge registered someone's arrival or departure: the tiles show it,
// and an open "Fin de service" pad has done its job.
watch(
  () => badge.presenceVersion,
  () => {
    if (endShiftMode.value) cancelPin()
    void loadShifts()
  },
)

function onFirstPinDone() {
  firstPinUser.value = null
  void goAfterLogin(router)
}

async function loadShifts() {
  try {
    shifts.value = (await ipc.listOpenShifts()) ?? []
  } catch {
    shifts.value = []
  }
}

// ── Start-up checks (§2.3, §8.1): the devices, before the users ──
interface Check extends DeviceStatus {
  /** The answer shown on the row ("connecté", "injoignable"...). */
  text: string
  /** Why a device is not reachable (tooltip, and the sheet's reason). */
  detail?: string
}
const checks = ref<Check[]>([])

/** A row, stamped with the time of the check (the sheet shows it). */
function row(c: Omit<Check, 'checkedAt'>): Check {
  return { ...c, checkedAt: Date.now() }
}

/** Reason in words for a device that only answers yes or no. */
function plainReason(state: Light, errKey: string): string {
  if (state === 'ok') return t('status_reason_ok')
  if (state === 'none') return t('status_reason_none')
  return t(errKey)
}

async function probeFdm(): Promise<Check> {
  await fdm.checkNow()
  const state: Light =
    fdm.severity === 'blocking' ? 'err' : fdm.severity === 'warning' ? 'warn' : 'ok'
  return row({
    key: 'fdm',
    name: 'FDM',
    state,
    text:
      state === 'err'
        ? t('check_offline')
        : state === 'warn'
          ? t('check_warning')
          : t('check_connected'),
    reason:
      translateFdmError(fdm.lastError, pos.language) ??
      (state === 'ok' ? t('status_reason_ok') : t('status_reason_fdm_offline')),
  })
}

async function probePrinter(
  key: string,
  labelKey: string,
  ask: () => Promise<boolean | null>,
): Promise<Check> {
  const answer = await ask().catch(() => null)
  const state: Light = answer === null ? 'none' : answer ? 'ok' : 'err'
  return row({
    key,
    name: t(labelKey),
    state,
    text:
      answer === null
        ? t('check_not_configured')
        : answer
          ? t('check_ready')
          : t('check_unreachable'),
    reason: plainReason(state, 'status_reason_printer_err'),
  })
}

// Informative like the printers: a terminal that does not answer never blocks the login.
async function probeTerminal(): Promise<Check | null> {
  const terminal = await ipc.checkPaymentTerminal().catch(() => null)
  if (!terminal?.configured) return null
  const state: Light = terminal.busy ? 'warn' : terminal.connected ? 'ok' : 'err'
  const text = terminal.busy
    ? t('check_payment_busy')
    : terminal.connected
      ? t('check_connected')
      : t('check_unreachable')
  return row({
    key: 'terminal',
    name: t('check_payment_terminal'),
    state,
    text,
    detail: terminal.detail ?? undefined,
    reason:
      state === 'ok' ? t('status_reason_ok') : [text, terminal.detail].filter(Boolean).join(': '),
  })
}

async function probeHubrise(): Promise<Check | null> {
  if (!integrations.hubriseEnabled) return null
  const hub = await ipc.onlineOrdersStatus().catch(() => null)
  const linked = hub !== null && hub.configured && !hub.auth_error && hub.sync.last_error === null
  const state: Light = hub === null ? 'none' : linked ? 'ok' : 'warn'
  return row({
    key: 'hubrise',
    name: t('online_orders_title'),
    state,
    text: linked ? t('check_connected') : t('check_not_connected'),
    reason: plainReason(state, 'status_reason_hubrise_warn'),
  })
}

async function probeMail(): Promise<Check> {
  const mail = await ipc.checkMailStatus().catch(() => null)
  const state: Light = mail?.configured ? (mail.reachable ? 'ok' : 'warn') : 'none'
  return row({
    key: 'mail',
    name: t('check_email'),
    state,
    text: mail?.configured
      ? mail.reachable
        ? t('check_reachable')
        : t('check_unreachable')
      : t('check_not_configured'),
    reason: plainReason(state, 'status_reason_mail_warn'),
  })
}

/** The start-up probes in display order; one may answer null (no row). */
const probes: [string, () => Promise<Check | null>][] = [
  ['fdm', probeFdm],
  ['ticket', () => probePrinter('ticket', 'check_ticket_printer', ipc.checkPrinter)],
  ['kitchen', () => probePrinter('kitchen', 'check_kitchen_printer', ipc.checkKitchenPrinter)],
  ['terminal', probeTerminal],
  ['hubrise', probeHubrise],
  ['mail', probeMail],
]

// One run at a time: a slow device (the payment terminal waits for its
// answer) must not be probed again by the next tick.
let checking = false

async function runChecks() {
  if (checking) return
  checking = true
  try {
    await probeDevices()
  } finally {
    checking = false
  }
}

async function probeDevices() {
  const list: Check[] = []
  for (const [, probe] of probes) {
    const c = await probe()
    if (c) list.push(c)
  }
  checks.value = list
}

// ── The status sheet (L2): a tap on a row ──────────────────────────
const openKey = ref<string | null>(null)
const retrying = ref(false)
const sheetDevice = computed(() => checks.value.find((c) => c.key === openKey.value) ?? null)

/** "Réessayer maintenant": run that device's check again, only. */
async function retryOpen() {
  const key = openKey.value
  const probe = probes.find(([k]) => k === key)?.[1]
  if (key === null || !probe || retrying.value) return
  retrying.value = true
  try {
    const fresh = await probe()
    checks.value = checks.value.map((c) => (c.key === key && fresh ? fresh : c))
  } finally {
    retrying.value = false
  }
}

function checkAria(c: Check): string {
  return t('status_light_aria', { name: c.name, state: t(stateWordKey(c.state)) })
}

const footerPlace = computed(() =>
  [pos.settings?.restaurantName, pos.settings?.terminalId].filter(Boolean).join(' · '),
)

// A device that drops while the login screen stays open must not stay
// green: the list is checked again every 30 s, as the header lights are.
const CHECKS_EVERY_MS = 30_000
let checksTimer: ReturnType<typeof setInterval> | undefined
onUnmounted(() => clearInterval(checksTimer))

onMounted(async () => {
  void runChecks()
  checksTimer = setInterval(() => void runChecks(), CHECKS_EVERY_MS)
  void loadShifts()
  try {
    // Presence-only staff (kitchen) never log in: no tile for them.
    savedUsers.value = (await ipc.listUsers()).filter((u) => !u.presence_only)
    if (savedUsers.value.length === 0) {
      showNumpad.value = true
    }
  } catch {
    showNumpad.value = true
  }
})

// ── Quick login (tap a tile) ───────────────────────────────────
async function quickLogin(user: User) {
  error.value = null
  if (user.has_pin) {
    // User has a PIN → show the PIN pad next to the tiles
    openPinOverlay(user)
    return
  }
  if (user.role === 'admin') {
    firstPinUser.value = { insz: user.insz, name: user.name }
    return
  }
  if (shiftStart(user)) {
    // On shift without a PIN: offer to log in or to end the shift.
    openPinOverlay(user)
    return
  }
  await loginWithoutPin(user)
}

async function loginWithoutPin(user: User) {
  // No PIN set → login directly + warning toast
  try {
    await auth.loginWithInsz(user.insz)
    toast.show(t('pin_not_set_warning'), 'warning', 5000)
    void goAfterLogin(router)
  } catch (e) {
    if (errorCode(e) === 'pin_setup_required') {
      firstPinUser.value = { insz: user.insz, name: user.name }
      return
    }
    error.value = describeError(e)
  }
}

// ── PIN numpad ─────────────────────────────────────────────────
function handlePinKey(value: string) {
  if (value === 'C') {
    pin.value = ''
  } else if (value === 'BS') {
    pin.value = pin.value.slice(0, -1)
  } else if (pin.value.length < 4) {
    pin.value += value
    // Auto-submit on 4th digit - no confirm button needed
    if (pin.value.length === 4) {
      submitPin()
    }
  }
}

async function submitPin() {
  if (!pinUser.value || pin.value.length !== 4) return
  pinError.value = null
  if (endShiftMode.value) {
    await finishShift(pinUser.value, pin.value)
    return
  }
  try {
    await auth.loginWithInsz(pinUser.value.insz, pin.value)
    void goAfterLogin(router)
  } catch (e) {
    pinError.value = describeError(e)
    pin.value = ''
  }
}

/** Clock the employee out (S event) and stay on the login screen. */
async function finishShift(user: User, userPin?: string) {
  try {
    const done = await auth.endShift(user.insz, userPin)
    if (done) toast.show(t('shift_ended', { name: user.name }), 'success')
    cancelPin()
    await loadShifts()
  } catch (e) {
    pinError.value = describeError(e)
    pin.value = ''
  }
}

function cancelPin() {
  pinMode.value = false
  pinUser.value = null
  pin.value = ''
  pinError.value = null
  endShiftMode.value = false
}

/** What the PIN pad of an employee on shift does: log in, or end the shift (the two buttons). */
function chooseShiftMode(end: boolean) {
  if (endShiftMode.value === end) return
  endShiftMode.value = end
  pin.value = ''
  pinError.value = null
}

/** The employee on shift is the one the panel is about. */
const pinOnShift = computed(() => (pinUser.value ? shiftStart(pinUser.value) !== null : false))

/** The title of the pad says which of the two it does (an employee on shift can do either). */
const pinTitle = computed(() => {
  if (endShiftMode.value) return t('end_shift')
  return pinOnShift.value ? t('login_action') : t('pin_code')
})

/** The language the selected tile follows: their own choice, else the terminal's. */
function userLanguageOf(user: User): AppLanguage {
  return pos.userLanguage(user.insz) ?? pos.terminalLanguage
}

/** Remember the language of the selected user on this terminal (applied when they log in). */
function chooseUserLanguage(user: User, language: AppLanguage) {
  pos.setUserLanguage(user.insz, language)
}

function toggleInsz() {
  showNumpad.value = !showNumpad.value
  insz.value = ''
  cancelPin()
}

// ── INSZ numpad (manual login) ─────────────────────────────────
function handleKey(value: string) {
  if (value === 'C') {
    insz.value = ''
  } else if (value === 'BS') {
    insz.value = insz.value.slice(0, -1)
  } else if (insz.value.length < 11) {
    insz.value += value
  }
}

async function submitInsz() {
  if (insz.value.length !== 11) {
    error.value = t('settings_err_11_digits_required')
    return
  }
  error.value = null
  try {
    // Manual INSZ login - no PIN (the backend will reject if PIN is
    // required, so the user must use the tile path for PIN-protected
    // accounts).
    await auth.loginWithInsz(insz.value)
    void goAfterLogin(router)
  } catch (e) {
    const code = errorCode(e)
    if (code === 'pin_setup_required') {
      firstPinUser.value = { insz: insz.value, name: nameOf(insz.value) }
    } else if (code === 'pin_required') {
      const known = savedUsers.value.find((u) => u.insz === insz.value)
      openPinOverlay(
        known ?? {
          insz: insz.value,
          name: insz.value,
          role: 'waiter',
          active: true,
          has_pin: true,
        },
      )
    } else {
      error.value = describeError(e)
    }
  }
}
</script>

<template>
  <div class="login">
    <!-- Left: the brand and the start-up checks (§2.3, §8.1). -->
    <section class="brand">
      <div class="brand-mark">
        <PiliLogo :height="120" color="var(--text-primary)" mark-color="var(--accent-primary)" />
        <span class="hanzi" lang="zh">霹雳</span>
      </div>
      <div class="checks">
        <div class="checks-label">{{ t('check_title') }}</div>
        <button
          v-for="c in checks"
          :key="c.key"
          type="button"
          class="check"
          :class="c.state"
          :title="c.detail"
          :aria-label="checkAria(c)"
          :data-testid="`check-${c.key}`"
          @click="openKey = c.key"
        >
          <span class="dot" />
          <span class="check-label">{{ c.name }}</span>
          <span class="check-text">{{ c.text }}</span>
        </button>
        <div class="brand-footer">
          <span>{{ footerPlace }}</span>
          <span>{{ t('by_nuage_magique') }}</span>
        </div>
        <div v-if="pos.settings?.posSwVersion" class="sw-version">
          {{ t('sw_version') }} {{ pos.settings.posSwVersion }}
        </div>
      </div>
    </section>

    <!-- Right: who is it, and their PIN, on the same screen. -->
    <section class="people">
      <div class="people-main">
        <h1 class="title">{{ t('who_are_you') }}</h1>
        <p
          v-if="auth.idleLockedAfterMin !== null"
          class="idle-notice"
          role="status"
          data-testid="idle-locked-notice"
        >
          {{ t('idle_locked_notice', { min: auth.idleLockedAfterMin }) }}
        </p>
        <p v-if="error" class="error-msg shake">{{ error }}</p>

        <div v-if="!showNumpad && savedUsers.length > 0" class="user-grid">
          <button
            v-for="u in savedUsers"
            :key="u.insz"
            class="user-btn"
            :class="{ selected: pinUser?.insz === u.insz }"
            @click="quickLogin(u)"
          >
            <span class="user-initial">{{ u.name.charAt(0) }}</span>
            <span class="user-text">
              <span class="user-name">{{ u.name }}</span>
              <span class="user-role">{{ t(`role_${u.role}`) }}</span>
              <span v-if="shiftStart(u)" class="user-shift on">
                <span class="shift-dot" />{{
                  t('on_shift_since', { time: formatTimestamp(shiftStart(u)!, formatTime) })
                }}
              </span>
              <span v-else class="user-shift">
                <span class="shift-dot" />{{ t('off_shift') }}
              </span>
            </span>
          </button>
        </div>

        <!-- INSZ numpad login -->
        <div v-if="showNumpad" class="numpad-section">
          <p class="numpad-label">INSZ</p>
          <div class="insz-display">
            <span
              v-for="(_, i) in 11"
              :key="i"
              class="digit"
              :class="{ filled: i < insz.length }"
              >{{ insz[i] ?? '' }}</span
            >
          </div>

          <div class="numpad">
            <button
              v-for="d in ['7', '8', '9', '4', '5', '6', '1', '2', '3']"
              :key="d"
              class="nk"
              @click="handleKey(d)"
            >
              {{ d }}
            </button>
            <button class="nk nk-clear" @click="handleKey('C')">C</button>
            <button class="nk" @click="handleKey('0')">0</button>
            <button class="nk nk-back" @click="handleKey('BS')">&#9003;</button>
          </div>

          <button class="submit-btn" :disabled="insz.length !== 11" @click="submitInsz">
            {{ t('login') }}
          </button>
        </div>

        <p v-if="badge.loginOn && !showNumpad" class="badge-hint" data-testid="badge-login-hint">
          {{ t('login_badge_hint') }}
        </p>

        <button v-if="savedUsers.length > 0" class="other-btn" @click="toggleInsz">
          {{ showNumpad ? t('back') : t('other_person_insz') }}
        </button>
      </div>

      <!-- PIN pad: logs in on the 4th digit, no button to confirm. -->
      <div v-if="pinMode && pinUser" class="pin-overlay">
        <div class="pin-head">
          <span class="pin-title" data-testid="pin-title">{{ pinTitle }}</span>
          <span class="pin-user">{{ pinUser.name }}</span>
        </div>
        <!-- R5: the selected person picks the language their screens use after the login. -->
        <div
          class="user-lang"
          role="group"
          :aria-label="t('user_menu_language')"
          data-testid="login-user-lang"
        >
          <button
            v-for="language in LANGUAGE_CHOICES"
            :key="language"
            type="button"
            class="lang-choice"
            :class="{ active: userLanguageOf(pinUser) === language }"
            :aria-pressed="userLanguageOf(pinUser) === language"
            :data-testid="`login-lang-${language}`"
            @click="chooseUserLanguage(pinUser, language)"
          >
            {{ t(`lang_short_${language}`) }}
          </button>
        </div>
        <p v-if="pinError" class="error-msg shake">{{ pinError }}</p>

        <!-- L1: an employee on shift chooses between logging in and ending the shift. -->
        <div
          v-if="pinUser.has_pin && pinOnShift"
          class="shift-choice"
          role="group"
          data-testid="shift-choice"
        >
          <button
            type="button"
            class="choice-btn login-mode-btn"
            :class="{ active: !endShiftMode }"
            :aria-pressed="!endShiftMode"
            @click="chooseShiftMode(false)"
          >
            {{ t('login_action') }}
          </button>
          <button
            type="button"
            class="choice-btn end-shift-btn"
            :class="{ active: endShiftMode }"
            :aria-pressed="endShiftMode"
            @click="chooseShiftMode(true)"
          >
            {{ t('end_shift_action') }}
          </button>
        </div>

        <template v-if="pinUser.has_pin">
          <div class="pin-display">
            <span
              v-for="i in 4"
              :key="i"
              class="pin-dot"
              :class="{ filled: i <= pin.length }"
            ></span>
          </div>

          <div class="numpad">
            <button
              v-for="d in ['7', '8', '9', '4', '5', '6', '1', '2', '3']"
              :key="d"
              class="nk"
              @click="handlePinKey(d)"
            >
              {{ d }}
            </button>
            <button class="nk nk-clear" @click="handlePinKey('C')">C</button>
            <button class="nk" @click="handlePinKey('0')">0</button>
            <button class="nk nk-back" @click="handlePinKey('BS')">&#9003;</button>
          </div>
          <span class="pin-hint">{{
            endShiftMode ? t('end_shift_hint') : t('pin_auto_hint')
          }}</span>
          <span
            v-if="endShiftMode && badge.readerOn"
            class="pin-hint"
            data-testid="end-shift-badge-hint"
            >{{ t('end_shift_badge_hint') }}</span
          >
        </template>
        <!-- On shift without a PIN: log in, or end the shift. -->
        <button v-else class="submit-btn" @click="loginWithoutPin(pinUser)">
          {{ pinOnShift ? t('login_action') : t('login') }}
        </button>

        <div class="pin-actions">
          <button class="pin-secondary" @click="cancelPin">{{ t('back') }}</button>
          <!-- Without a PIN there is no pad: the end of shift is a button of its own. -->
          <button
            v-if="pinOnShift && !pinUser.has_pin"
            class="pin-secondary end-shift-btn"
            @click="finishShift(pinUser)"
          >
            {{ t('end_shift_action') }}
          </button>
        </div>
      </div>
    </section>

    <PinDialog
      v-if="firstPinUser"
      :insz="firstPinUser.insz"
      :user-name="firstPinUser.name"
      first-login
      @done="onFirstPinDone"
      @cancel="firstPinUser = null"
    />

    <DeviceStatusSheet
      v-if="sheetDevice"
      :device="sheetDevice"
      :busy="retrying"
      @retry="retryOpen"
      @close="openKey = null"
    />
  </div>
</template>

<style scoped>
.login {
  flex: 1;
  min-height: 0;
  display: flex;
  background: var(--bg-primary);
}

/* ── Left: brand and checks ─────────────────────────────────────── */
.brand {
  width: 720px;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  padding: 80px;
}
.brand-mark {
  display: flex;
  flex-direction: column;
  gap: 28px;
}
.sw-version {
  margin-top: 8px;
  font-family: var(--font-mono);
  font-size: 13px;
  color: var(--text-secondary);
  opacity: 0.8;
}
.hanzi {
  font-family: var(--font-zh);
  font-size: 40px;
  font-weight: var(--font-weight-bold);
  color: var(--text-secondary);
  line-height: 1;
}

.checks {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.checks-label {
  margin-bottom: 8px;
  font-family: var(--font-mono);
  font-size: 14px;
  font-weight: var(--font-weight-bold);
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--text-secondary);
}
.check {
  width: 100%;
  text-align: left;
  color: inherit;
  /* A real button: the row is 44 px, the hit area grows to 48 px. */
  min-height: 48px;
  display: grid;
  grid-template-columns: 24px 1fr auto;
  gap: 12px;
  align-items: center;
  border-bottom: 1px solid var(--border);
  font-family: var(--font-mono);
  font-size: 18px;
}
.check .dot {
  width: 10px;
  height: 10px;
  border-radius: 50%;
}
.check-label {
  color: var(--text-secondary);
}
.check-text {
  font-weight: var(--font-weight-bold);
}
.check.ok .dot {
  background: var(--accent-success);
}
.check.ok .check-text {
  color: var(--accent-success);
}
.check.warn .dot {
  background: var(--accent-warning);
}
.check.warn .check-text {
  color: var(--accent-warning);
}
.check.err .dot {
  background: var(--accent-danger);
}
.check.err .check-text {
  color: var(--accent-danger);
}
.check.none .dot {
  background: var(--text-secondary);
  opacity: 0.4;
}
.check.none .check-text {
  color: var(--text-secondary);
}

.brand-footer {
  display: flex;
  justify-content: space-between;
  gap: 16px;
  margin-top: 24px;
  font-family: var(--font-mono);
  font-size: 15px;
  color: var(--text-secondary);
}

/* ── Right: people and PIN ──────────────────────────────────────── */
.people {
  flex: 1;
  min-width: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  gap: 56px;
  padding: 80px 72px;
  background: var(--bg-secondary);
  border-left: 1px solid var(--border);
}

.people-main {
  display: flex;
  flex-direction: column;
  gap: 28px;
  min-height: 0;
}

.title {
  font-size: 40px;
  font-weight: var(--font-weight-heavy);
}

/* Why the till is locked: amber, the colour of "waiting", not an error. */
.idle-notice {
  align-self: flex-start;
  padding: var(--space-sm) var(--space-md);
  border-radius: var(--radius-sm);
  border: 1px solid var(--accent-warning);
  color: var(--accent-warning);
  font-size: 18px;
  font-weight: var(--font-weight-bold);
}

.error-msg {
  align-self: flex-start;
  padding: var(--space-sm) var(--space-md);
  border-radius: var(--radius-sm);
  border: 1px solid var(--accent-danger);
  color: var(--accent-danger);
  font-size: 16px;
}

.user-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 16px;
  align-content: start;
  overflow-y: auto;
}

.user-btn {
  display: flex;
  align-items: center;
  gap: 20px;
  padding: 24px;
  min-height: 150px;
  border-radius: 14px;
  background: var(--bg-surface);
  color: var(--text-primary);
  text-align: left;
  transition: transform var(--tap-duration) ease;
}
.user-btn:active {
  transform: scale(var(--tap-scale));
}
.user-btn.selected {
  box-shadow: inset 0 0 0 3px var(--selected-bg);
}

.user-initial {
  width: 72px;
  height: 72px;
  flex-shrink: 0;
  border-radius: 50%;
  background: var(--border);
  font-size: 32px;
  font-weight: var(--font-weight-heavy);
  display: flex;
  align-items: center;
  justify-content: center;
}
.user-btn.selected .user-initial {
  background: var(--selected-bg);
  color: var(--selected-fg);
}

.user-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}
.user-name {
  font-size: 26px;
  font-weight: var(--font-weight-heavy);
  line-height: 1.2;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.user-role {
  font-size: 16px;
  color: var(--text-secondary);
}
.user-shift {
  margin-top: 4px;
  display: flex;
  align-items: center;
  gap: 8px;
  font-family: var(--font-mono);
  font-size: 14px;
  color: var(--text-secondary);
  white-space: nowrap;
}
.shift-dot {
  flex-shrink: 0;
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: currentColor;
}
.user-shift.on {
  color: var(--accent-success);
}

.other-btn {
  margin-top: auto;
  align-self: flex-start;
  height: 56px;
  padding: 0 24px;
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-size: 18px;
  font-weight: var(--font-weight-bold);
  transition: transform var(--tap-duration) ease;
}
.other-btn:active {
  transform: scale(var(--tap-scale));
}

/* INSZ entry */
.numpad-section {
  display: flex;
  flex-direction: column;
  gap: 16px;
  align-items: flex-start;
}
.numpad-label {
  font-family: var(--font-mono);
  font-size: 14px;
  font-weight: var(--font-weight-bold);
  letter-spacing: 0.08em;
  color: var(--text-secondary);
}
.insz-display {
  display: flex;
  gap: 6px;
}
.digit {
  width: 44px;
  height: 56px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border);
  font-family: var(--font-mono);
  font-size: 26px;
  font-weight: var(--font-weight-bold);
  display: flex;
  align-items: center;
  justify-content: center;
}
.digit.filled {
  border-color: var(--text-primary);
}

/* PIN pad */
.pin-overlay {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 28px;
}
.pin-head {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
}
.pin-title {
  font-size: 18px;
  color: var(--text-secondary);
}
.pin-user {
  font-size: 36px;
  font-weight: var(--font-weight-heavy);
}
.pin-display {
  display: flex;
  gap: 20px;
}
.pin-dot {
  width: 22px;
  height: 22px;
  border-radius: 50%;
  background: var(--bg-surface);
}
.pin-dot.filled {
  background: var(--accent-primary);
}

.numpad {
  display: grid;
  grid-template-columns: repeat(3, 128px);
  gap: 8px;
}
.nk {
  height: 88px;
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-family: var(--font-mono);
  font-size: 30px;
  font-weight: var(--font-weight-bold);
  transition: transform var(--tap-duration) ease;
}
.nk:active {
  transform: scale(var(--tap-scale));
  background: var(--bg-pressed);
}
.nk-clear {
  color: var(--accent-warning);
}
.nk-back {
  color: var(--accent-danger);
}

.badge-hint {
  font-family: var(--font-mono);
  font-size: 16px;
  color: var(--text-secondary);
}

.pin-hint {
  font-family: var(--font-mono);
  font-size: 14px;
  color: var(--text-secondary);
}

.pin-actions {
  display: flex;
  gap: 8px;
}
.pin-secondary {
  height: 56px;
  padding: 0 24px;
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-size: 17px;
  font-weight: var(--font-weight-bold);
  transition: transform var(--tap-duration) ease;
}
.pin-secondary:active {
  transform: scale(var(--tap-scale));
}
.pin-actions .end-shift-btn {
  border: 1px solid var(--border);
  background: transparent;
}

/* R5: the language of the selected person, FR · 中文 · EN. */
.user-lang {
  display: flex;
  gap: 8px;
}
.lang-choice {
  min-width: 72px;
  height: 48px;
  padding: 0 16px;
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-size: 17px;
  font-weight: var(--font-weight-bold);
}
.lang-choice.active {
  background: var(--selected-bg);
  color: var(--selected-fg);
}

/* L1: log in or end the shift, two buttons the width of the pad. */
.shift-choice {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
  width: 400px;
}
.choice-btn {
  height: 56px;
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-size: 17px;
  font-weight: var(--font-weight-bold);
  transition: transform var(--tap-duration) ease;
}
.choice-btn:active {
  transform: scale(var(--tap-scale));
}
.choice-btn.active {
  background: var(--selected-bg);
  color: var(--selected-fg);
}

/* Volt: the screen's main action (log in). */
.submit-btn {
  height: 80px;
  min-width: 400px;
  padding: 0 28px;
  border-radius: var(--radius-md);
  background: var(--accent-primary);
  color: var(--text-on-accent);
  font-size: 22px;
  font-weight: var(--font-weight-heavy);
  transition: transform var(--tap-duration) ease;
}
.submit-btn:active {
  transform: scale(var(--tap-scale));
}
.submit-btn:disabled {
  opacity: 0.3;
  pointer-events: none;
}
</style>
