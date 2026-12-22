<script setup lang="ts">
import type { MenuItem } from '../types'
import { useI18n } from '../i18n'
import MenuItemButton from './MenuItemButton.vue'

const { t } = useI18n()

const {
  items,
  categoryColor = undefined,
  categoryColors = undefined,
  cartQuantities = undefined,
  highlightId = null,
  emptyText = undefined,
  columns = 5,
} = defineProps<{
  items: MenuItem[]
  categoryColor?: string | null
  /** The colour of each product's own category (the "Favoris" tab mixes categories); beats `categoryColor`. */
  categoryColors?: Map<number, string | null>
  /** Quantity already in the cart, per product id. */
  cartQuantities?: Map<number, number>
  /** The product OK of the code pad would add, ringed. */
  highlightId?: number | null
  /** Text of an empty grid (the code pad found nothing); "Aucun article" by default. */
  emptyText?: string
  /** Columns of the grid: 5, or 4 beside the code pad. */
  columns?: number
}>()

const emit = defineEmits<{
  addItem: [item: MenuItem]
}>()
</script>

<template>
  <!-- 5 columns (buttons ~230 × 120 px, above the §4.1 minimum of
       140 × 100; deliberate deviation from §3's 4 columns), vertical
       scroll with touch inertia. -->
  <div class="menu-grid scroll-touch" :style="{ '--grid-columns': columns }">
    <MenuItemButton
      v-for="item in items"
      :key="item.id"
      :item="item"
      :category-color="categoryColors?.get(item.category_id) ?? categoryColor ?? undefined"
      :in-cart="cartQuantities?.get(item.id) ?? 0"
      :highlighted="item.id === highlightId"
      @add="emit('addItem', $event)"
    />
    <div v-if="items.length === 0" class="empty">
      {{ emptyText ?? t('no_items') }}
    </div>
  </div>
</template>

<style scoped>
.menu-grid {
  display: grid;
  grid-template-columns: repeat(var(--grid-columns, 5), minmax(0, 1fr));
  gap: 8px;
  padding: 16px;
  overflow-y: auto;
  -webkit-overflow-scrolling: touch;
  overscroll-behavior-y: contain;
  flex: 1;
  align-content: start;
}

.empty {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-secondary);
  font-size: var(--font-size-lg);
  padding: var(--space-xl);
}
</style>
