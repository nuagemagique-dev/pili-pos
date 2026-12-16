<script setup lang="ts">
// Settings panel "Carte" (managers): opens the menu editor. The menu is the POS's own.
import { useRouter } from 'vue-router'
import { useI18n } from '../i18n'

const { t } = useI18n()
const router = useRouter()
</script>

<template>
  <section class="menu-editor-panel" data-testid="menu-editor-panel">
    <h2>{{ t('menu_editor_title') }}</h2>
    <p class="note">{{ t('menu_editor_note') }}</p>
    <button
      class="open-btn"
      data-testid="menu-editor-open"
      @click="router.push({ name: 'menu-editor' })"
    >
      {{ t('menu_editor_open') }}
    </button>
  </section>
</template>

<style scoped>
.menu-editor-panel {
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.menu-editor-panel h2 {
  font-size: 28px;
  font-weight: var(--font-weight-heavy);
  line-height: 1.2;
}
.note {
  font-size: 16px;
  color: var(--text-secondary);
}
.open-btn {
  height: 64px;
  border-radius: var(--radius-md);
  background: var(--bg-primary);
  color: var(--text-primary);
  border: 2px solid var(--accent-info);
  font-size: 18px;
  font-weight: var(--font-weight-bold);
  transition: transform var(--tap-duration) ease;
}
.open-btn:active {
  transform: scale(var(--tap-scale));
}
.open-btn:disabled {
  opacity: 0.4;
}
</style>
