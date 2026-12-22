<script setup lang="ts">
// "À emporter, payer au retrait": when the customer comes, typed on the shared numeric pad
// ("1930" reads 19:30). Optional: "Sans heure" sends the order without one.
import { computed, ref } from 'vue'
import NumPad from './NumPad.vue'
import { useI18n } from '../i18n'
import { timeDisplay, timeKey, timeValue } from '../utils/takeaway'

const { initial = null } = defineProps<{
  /** The time being edited ("19:30"). */
  initial?: string | null
}>()

const emit = defineEmits<{
  /** The time (`HH:MM`), or null for none. */
  confirm: [time: string | null]
  cancel: []
}>()

const { t } = useI18n()

const digits = ref((initial ?? '').replace(/\D/gu, ''))
const time = computed(() => timeValue(digits.value))
</script>

<template>
  <div class="backdrop" @click.self="emit('cancel')">
    <div class="dialog" role="dialog" :aria-label="t('pickup_title')">
      <h2 class="title">{{ t('pickup_title') }}</h2>
      <p class="hint">{{ t('pickup_time_hint') }}</p>
      <p class="time" data-testid="pickup-time-value">{{ timeDisplay(digits) }}</p>
      <NumPad :model-value="digits" @update:model-value="digits = timeKey(digits, $event)" />
      <div class="actions">
        <button class="btn btn-skip" data-testid="pickup-no-time" @click="emit('confirm', null)">
          {{ t('pickup_no_time') }}
        </button>
        <button
          class="btn btn-ok"
          data-testid="pickup-ok"
          :disabled="time === null"
          @click="emit('confirm', time)"
        >
          {{ t('validate') }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.backdrop {
  position: fixed;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(0, 0, 0, 0.6);
  z-index: 50;
}
.dialog {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: var(--space-md);
  padding: var(--space-lg);
  border-radius: var(--radius-md);
  background: var(--bg-secondary);
}
.title {
  font-size: var(--font-size-lg);
  font-weight: var(--font-weight-bold);
}
.hint {
  font-size: 16px;
  color: var(--text-secondary);
}
.time {
  min-height: 1.2em;
  font-family: var(--font-mono);
  font-size: var(--font-size-xl);
  font-weight: var(--font-weight-bold);
  color: var(--accent-primary);
  font-variant-numeric: tabular-nums;
}
.actions {
  display: flex;
  gap: var(--space-sm);
  width: 100%;
}
.btn {
  flex: 1;
  height: 56px;
  font-size: var(--font-size-md);
  font-weight: var(--font-weight-bold);
  border-radius: var(--radius-md);
  transition: transform var(--tap-duration) ease;
}
.btn:active {
  transform: scale(var(--tap-scale));
}
.btn-skip {
  background: var(--bg-surface);
  color: var(--text-secondary);
}
.btn-ok {
  background: var(--accent-primary);
  color: var(--text-on-accent);
}
.btn-ok:disabled {
  opacity: 0.4;
}
</style>
