import { describe, expect, it } from 'vite-plus/test'
import { ref } from 'vue'
import { runOnce } from './inFlight'

describe('runOnce', () => {
  it('ignores a second tap while the first is in flight', async () => {
    const busy = ref(false)
    let calls = 0
    let release: () => void = () => {}
    const action = async () => {
      calls++
      await new Promise<void>((resolve) => {
        release = resolve
      })
    }
    const first = runOnce(busy, action)
    expect(busy.value).toBe(true)
    expect(await runOnce(busy, action)).toBe(false)
    release()
    expect(await first).toBe(true)
    expect(calls).toBe(1)
    expect(busy.value).toBe(false)
  })

  it('frees the flag when the action throws', async () => {
    const busy = ref(false)
    await expect(runOnce(busy, () => Promise.reject(new Error('refused')))).rejects.toThrow(
      'refused',
    )
    expect(busy.value).toBe(false)
  })
})
