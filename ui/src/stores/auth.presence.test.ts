import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vite-plus/test'

type Handler = (event: { payload: unknown }) => void
const handlers = vi.hoisted(() => new Map<string, Handler>())
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((topic: string, handler: Handler) => {
    handlers.set(topic, handler)
    return Promise.resolve(() => {})
  }),
}))
vi.mock('../api/ipc', () => ({}))
vi.mock('../i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
vi.mock('../utils/errorMessages', () => ({ describeError: (e: string) => e }))

import { useAuthStore } from './auth'
import { useToastStore } from './toast'

describe('presence toasts follow the engine', () => {
  beforeEach(async () => {
    // The toast store's cleanup loop uses window timers; the test runs in node.
    vi.stubGlobal('window', globalThis)
    setActivePinia(createPinia())
    handlers.clear()
    await useAuthStore().listenPresenceFailed()
  })

  it('dismisses the failure toast of that employee and says it is registered', () => {
    const toasts = useToastStore()
    handlers.get('presence-failed')?.({ payload: { insz: '1', clockIn: true, error: 'x' } })
    expect(toasts.toasts.map((t) => t.variant)).toEqual(['error'])
    handlers.get('presence-registered')?.({ payload: { insz: '1' } })
    expect(toasts.toasts.map((t) => t.variant)).toEqual(['success'])
  })

  it('shows nothing when no failure toast was on screen, or for another employee', () => {
    const toasts = useToastStore()
    handlers.get('presence-registered')?.({ payload: { insz: '1' } })
    expect(toasts.toasts).toEqual([])
    handlers.get('presence-failed')?.({ payload: { insz: '1', clockIn: true, error: 'x' } })
    handlers.get('presence-registered')?.({ payload: { insz: '2' } })
    expect(toasts.toasts.map((t) => t.variant)).toEqual(['error'])
  })
})
