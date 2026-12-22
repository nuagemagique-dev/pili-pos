<script setup lang="ts">
// The bar / kitchen printers for Settings ("Imprimantes bar et cuisine", manager only: the engine
// refuses the write to anyone else). The printers, then which one gets each category, with an
// exception per product. An empty list keeps the single printer of the installation. Never fiscal.
import { computed, onMounted, ref } from 'vue'
import * as ipc from '../api/ipc'
import { useI18n } from '../i18n'
import type { Category, MenuItem } from '../types'
import { describeError } from '../utils/errorMessages'
import {
  addPrinter,
  categoryPrinter,
  nextLanguage,
  PRINTER_ADDRESS_MAX,
  PRINTER_NAME_MAX,
  printerAddressOk,
  printerNameOk,
  removePrinter,
  routeOf,
  SLIP_PRINTERS_MAX,
  withRoute,
} from '../utils/slipPrinters'
import TextKeypad from './TextKeypad.vue'

const { t } = useI18n()

const stored = ref<ipc.SlipPrinters | null>(null)
const draft = ref<ipc.SlipPrinters>({ printers: [], categories: [], products: [] })
const categories = ref<Category[]>([])
const products = ref<Record<number, MenuItem[]>>({})
const openCategory = ref<number | null>(null)
const states = ref<Record<number, boolean>>({})
const saved = ref(false)
const busy = ref(false)
const error = ref<string | null>(null)

/** The keypad that is open: a new printer (name then address) or one field of a printer. */
type Entry =
  | { field: 'name'; id: number | null }
  | { field: 'address'; id: number | null; name: string }
const entry = ref<Entry | null>(null)

const copy = (list: ipc.SlipPrinters): ipc.SlipPrinters => JSON.parse(JSON.stringify(list))

function adopt(list: ipc.SlipPrinters) {
  stored.value = list
  draft.value = copy(list)
}

async function check() {
  try {
    const answers = await ipc.checkSlipPrinters()
    states.value = Object.fromEntries(answers.map((a) => [a.id, a.connected]))
  } catch {
    states.value = {}
  }
}

onMounted(async () => {
  try {
    const [list, cats] = await Promise.all([ipc.getSlipPrinters(), ipc.getCategories()])
    categories.value = cats
    adopt(list)
    void check()
  } catch (e) {
    error.value = describeError(e)
  }
})

const dirty = computed(
  () => stored.value !== null && JSON.stringify(draft.value) !== JSON.stringify(stored.value),
)
const full = computed(() => draft.value.printers.length >= SLIP_PRINTERS_MAX)

function change(next: ipc.SlipPrinters) {
  draft.value = next
  saved.value = false
}

function edit(id: number, patch: Partial<ipc.SlipPrinter>) {
  change({
    ...draft.value,
    printers: draft.value.printers.map((p) => (p.id === id ? { ...p, ...patch } : p)),
  })
}

const entryInitial = computed(() => {
  const e = entry.value
  const printer = draft.value.printers.find((p) => p.id === e?.id)
  if (!e || !printer) return ''
  return e.field === 'name' ? printer.name : printer.address
})

function entryValid(text: string): boolean {
  const e = entry.value
  if (e?.field === 'name') return printerNameOk(draft.value, text, e.id ?? undefined)
  return printerAddressOk(text)
}

function onEntry(text: string) {
  const e = entry.value
  entry.value = null
  if (!e) return
  if (e.id !== null) {
    edit(e.id, { [e.field]: text.trim() })
  } else if (e.field === 'name') {
    entry.value = { field: 'address', id: null, name: text }
  } else {
    change(addPrinter(draft.value, e.name, text))
  }
}

async function toggleCategory(id: number) {
  if (openCategory.value === id) {
    openCategory.value = null
    return
  }
  try {
    products.value[id] ??= await ipc.getMenuItems(id)
    openCategory.value = id
  } catch (e) {
    error.value = describeError(e)
  }
}

const exceptions = (categoryId: number) =>
  (products.value[categoryId] ?? []).filter((p) => routeOf(draft.value.products, p.id) !== null)
    .length

function setCategory(id: number, printerId: number) {
  change({ ...draft.value, categories: withRoute(draft.value.categories, id, printerId) })
}

function setProduct(id: number, printerId: number | null) {
  change({ ...draft.value, products: withRoute(draft.value.products, id, printerId) })
}

async function save() {
  error.value = null
  busy.value = true
  try {
    adopt(await ipc.setSlipPrinters(draft.value))
    saved.value = true
    void check()
  } catch (e) {
    error.value = describeError(e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <section class="slip-printers-panel" data-testid="slip-printers-panel">
    <h2>{{ t('slip_printers_title') }}</h2>

    <p v-if="error" class="call-error" role="alert" data-testid="slip-printers-error">
      {{ error }}
    </p>
    <p class="panel-note">{{ t('slip_printers_note') }}</p>

    <template v-if="stored">
      <p v-if="draft.printers.length === 0" class="panel-note" data-testid="slip-printers-empty">
        {{ t('slip_printers_empty') }}
      </p>
      <div
        v-for="(printer, i) in draft.printers"
        :key="printer.id"
        class="printer"
        :data-testid="`slip-printer-${printer.id}`"
      >
        <div class="fields">
          <button
            class="field name"
            data-testid="slip-printer-name"
            @click="entry = { field: 'name', id: printer.id }"
          >
            {{ printer.name }}
          </button>
          <button
            class="field"
            data-testid="slip-printer-address"
            @click="entry = { field: 'address', id: printer.id, name: printer.name }"
          >
            {{ printer.address }}
          </button>
          <button
            class="field paper"
            :aria-label="t('slip_printers_paper')"
            data-testid="slip-printer-paper"
            @click="edit(printer.id, { paperMm: printer.paperMm === 80 ? 58 : 80 })"
          >
            {{ printer.paperMm }} mm
          </button>
          <button
            class="field language"
            :aria-label="`${t('slip_printers_language')} : ${t(`slip_language_${printer.language}`)}`"
            data-testid="slip-printer-language"
            @click="edit(printer.id, { language: nextLanguage(printer.language) })"
          >
            {{ t(`slip_language_${printer.language}`) }}
          </button>
          <button
            class="field remove"
            :aria-label="t('slip_printers_remove')"
            data-testid="slip-printer-remove"
            @click="change(removePrinter(draft, printer.id))"
          >
            ✕
          </button>
        </div>
        <span
          v-if="printer.id in states"
          class="state"
          :class="states[printer.id] ? 'ok' : 'err'"
          data-testid="slip-printer-state"
          >{{ t(states[printer.id] ? 'status_state_ok' : 'status_state_err') }}</span
        >
        <span v-if="i === 0 && draft.printers.length > 1" class="panel-note">{{
          t('slip_printers_default')
        }}</span>
      </div>

      <template v-if="draft.printers.length > 1">
        <h3>{{ t('slip_printers_routes') }}</h3>
        <div
          v-for="category in categories"
          :key="category.id"
          class="category"
          :data-testid="`slip-category-${category.id}`"
        >
          <button
            class="field name"
            :aria-expanded="openCategory === category.id"
            data-testid="slip-category-open"
            @click="toggleCategory(category.id)"
          >
            {{ openCategory === category.id ? '▾' : '▸' }} {{ category.name }}
            <span v-if="exceptions(category.id)" class="panel-note"
              >({{ t('slip_printers_exceptions', { n: exceptions(category.id) }) }})</span
            >
          </button>
          <div class="choices" role="radiogroup" :aria-label="category.name">
            <button
              v-for="printer in draft.printers"
              :key="printer.id"
              class="choice"
              role="radio"
              :aria-checked="categoryPrinter(draft, category.id) === printer.id"
              :class="{ active: categoryPrinter(draft, category.id) === printer.id }"
              @click="setCategory(category.id, printer.id)"
            >
              {{ printer.name }}
            </button>
          </div>
          <template v-if="openCategory === category.id">
            <div
              v-for="product in products[category.id]"
              :key="product.id"
              class="product"
              :data-testid="`slip-product-${product.id}`"
            >
              <span class="product-name">{{ product.name }}</span>
              <div class="choices" role="radiogroup" :aria-label="product.name">
                <button
                  class="choice"
                  role="radio"
                  :aria-checked="routeOf(draft.products, product.id) === null"
                  :class="{ active: routeOf(draft.products, product.id) === null }"
                  @click="setProduct(product.id, null)"
                >
                  {{ t('slip_printers_follow') }}
                </button>
                <button
                  v-for="printer in draft.printers"
                  :key="printer.id"
                  class="choice"
                  role="radio"
                  :aria-checked="routeOf(draft.products, product.id) === printer.id"
                  :class="{ active: routeOf(draft.products, product.id) === printer.id }"
                  @click="setProduct(product.id, printer.id)"
                >
                  {{ printer.name }}
                </button>
              </div>
            </div>
          </template>
        </div>
      </template>

      <div class="actions">
        <button
          class="act"
          :disabled="full"
          data-testid="slip-printers-add"
          @click="entry = { field: 'name', id: null }"
        >
          {{ t('slip_printers_add') }}
        </button>
        <button
          class="act save"
          :disabled="busy || !dirty"
          data-testid="slip-printers-save"
          @click="save"
        >
          {{ t('quick_notes_save') }}
        </button>
      </div>
      <p v-if="saved && !dirty" class="state-ok" data-testid="slip-printers-saved">
        {{ t('slip_printers_saved') }}
      </p>
    </template>

    <TextKeypad
      v-if="entry"
      :key="entry.field"
      :title="t(entry.field === 'name' ? 'slip_printers_name' : 'slip_printers_address')"
      :initial="entryInitial"
      :max-len="entry.field === 'name' ? PRINTER_NAME_MAX : PRINTER_ADDRESS_MAX"
      :symbols="entry.field === 'name' ? ['é', 'è', 'à', '-', '\''] : ['.', ':', '-']"
      :space="entry.field === 'name'"
      case-toggle
      :valid="entryValid"
      @confirm="onEntry"
      @cancel="entry = null"
    />
  </section>
</template>

<style scoped>
.slip-printers-panel {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.slip-printers-panel h2 {
  font-size: 28px;
  font-weight: var(--font-weight-heavy);
  line-height: 1.2;
}
.slip-printers-panel h3 {
  font-size: 19px;
  font-weight: var(--font-weight-bold);
  margin-top: 8px;
}
.panel-note {
  font-size: 15px;
  color: var(--text-secondary);
}
.call-error {
  font-size: 15px;
  color: var(--accent-danger);
  overflow-wrap: anywhere;
}
.state-ok,
.state.ok {
  color: var(--accent-success);
}
.state.err {
  color: var(--accent-danger);
}
.state {
  font-size: 15px;
}
.printer,
.category {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 8px 0;
  border-bottom: 1px solid var(--border);
}
.fields {
  display: flex;
  gap: 8px;
}
.field {
  min-height: 48px;
  padding: 4px 12px;
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-size: 16px;
  text-align: left;
  overflow-wrap: anywhere;
}
.fields .field {
  flex: 1;
  min-width: 0;
}
.field.name {
  font-weight: var(--font-weight-bold);
}
.fields .field.paper {
  flex: 0 0 76px;
  text-align: center;
}
.fields .field.language {
  flex: 0 0 170px;
  text-align: center;
}
.fields .field.remove {
  flex: 0 0 48px;
  text-align: center;
  color: var(--accent-danger);
}
.choices {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.choice {
  min-height: 48px;
  padding: 0 14px;
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-size: 15px;
}
.choice.active {
  background: var(--accent-primary);
  color: var(--text-on-accent);
  font-weight: var(--font-weight-bold);
}
.product {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 8px 0 8px 16px;
}
.product-name {
  font-size: 16px;
}
.actions {
  display: flex;
  gap: 8px;
}
.act {
  flex: 1;
  height: 56px;
  padding: 0 16px;
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-size: 16px;
  font-weight: var(--font-weight-bold);
  transition: transform var(--tap-duration) ease;
}
.act.save {
  background: var(--accent-primary);
  color: var(--text-on-accent);
}
.act:active {
  transform: scale(var(--tap-scale));
}
.act:disabled {
  opacity: 0.4;
}
</style>
