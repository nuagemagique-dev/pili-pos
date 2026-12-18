import type { Ref } from 'vue'

/**
 * Run `action` unless one is already running under `busy`: a second tap
 * while the first is in flight does nothing (a double tap must never sign
 * two fiscal events). `busy` is true for the whole run, also when it throws.
 * Returns whether `action` ran.
 */
export async function runOnce(busy: Ref<boolean>, action: () => Promise<void>): Promise<boolean> {
  if (busy.value) return false
  busy.value = true
  try {
    await action()
  } finally {
    busy.value = false
  }
  return true
}
