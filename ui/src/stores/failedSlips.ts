import { defineStore } from 'pinia'
import { ref } from 'vue'
import * as ipc from '../api/ipc'
import { useI18n } from '../i18n'
import { describeError } from '../utils/errorMessages'
import { useToastStore } from './toast'

/** The bar / kitchen slips that did not come out, kept by the engine to print them again. */
export const useFailedSlipsStore = defineStore('failedSlips', () => {
  const slips = ref<ipc.FailedSlip[]>([])
  const busy = ref(false)

  /** A failed read keeps what is shown (nobody logged in: nothing to show). */
  async function refresh() {
    try {
      slips.value = await ipc.listFailedSlips()
    } catch {
      // Kept as it is.
    }
  }

  async function run(action: () => Promise<void>) {
    if (busy.value) return
    busy.value = true
    try {
      await action()
    } catch (e) {
      useToastStore().show(describeError(e), 'error')
    } finally {
      await refresh()
      busy.value = false
    }
  }

  function reprint(id: number) {
    return run(async () => {
      const outcome = await ipc.reprintFailedSlip(id)
      const { t } = useI18n()
      if (outcome === 'printed') useToastStore().show(t('failed_slip_printed'), 'success')
      if (outcome === 'failed') useToastStore().show(t('failed_slip_again'), 'warning')
    })
  }

  function dismiss(id: number) {
    return run(() => ipc.dismissFailedSlip(id))
  }

  return { slips, busy, refresh, reprint, dismiss }
})
