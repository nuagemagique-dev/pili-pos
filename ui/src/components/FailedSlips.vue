<script setup lang="ts">
// The bar / kitchen slips that did not come out, in the sheet of the kitchen light: which printer,
// which table, and "Réimprimer" for each.
import { useI18n } from '../i18n'
import { useFailedSlipsStore } from '../stores/failedSlips'

const failed = useFailedSlipsStore()
const { t } = useI18n()
</script>

<template>
  <section v-if="failed.slips.length" class="failed-slips" data-testid="failed-slips">
    <h3>{{ t('failed_slips_title') }}</h3>
    <div class="list">
      <div v-for="slip in failed.slips" :key="slip.id" class="row" data-testid="failed-slip">
        <span class="what">
          <strong>{{ slip.label || t('failed_slip_direct') }}</strong>
          <span class="where">{{ [slip.printerName, slip.time].filter(Boolean).join(' · ') }}</span>
        </span>
        <button
          class="btn primary"
          :disabled="failed.busy"
          data-testid="failed-slip-reprint"
          @click="failed.reprint(slip.id)"
        >
          {{ t('failed_slip_reprint') }}
        </button>
        <button
          class="btn"
          :disabled="failed.busy"
          data-testid="failed-slip-dismiss"
          @click="failed.dismiss(slip.id)"
        >
          {{ t('failed_slip_dismiss') }}
        </button>
      </div>
    </div>
  </section>
</template>

<style scoped>
.failed-slips h3 {
  font-size: var(--font-size-md);
  font-weight: var(--font-weight-bold);
}
.list {
  max-height: 40vh;
  overflow-y: auto;
}
.row {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  padding: 8px 0;
  border-bottom: 1px solid var(--border);
}
.what {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  overflow-wrap: anywhere;
}
.where {
  font-size: var(--font-size-sm);
  color: var(--text-secondary);
}
.btn {
  height: 56px;
  padding: 0 16px;
  flex-shrink: 0;
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-size: var(--font-size-md);
  font-weight: var(--font-weight-bold);
}
.btn.primary {
  background: var(--accent-primary);
  color: var(--text-on-accent);
}
.btn:disabled {
  opacity: 0.5;
}
</style>
