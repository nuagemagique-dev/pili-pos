import { describe, expect, it } from 'vite-plus/test'
import { extraName } from './webshopExtras'

const chopsticks = { name: 'Baguettes', name_zh: '筷子', name_en: 'Chopsticks' }

describe('extraName', () => {
  it('follows the language of the screen', () => {
    expect(extraName(chopsticks, 'fr')).toBe('Baguettes')
    expect(extraName(chopsticks, 'zh')).toBe('筷子')
    expect(extraName(chopsticks, 'en')).toBe('Chopsticks')
  })

  it('falls back to the French name when a translation is missing', () => {
    expect(extraName({ ...chopsticks, name_zh: '' }, 'zh')).toBe('Baguettes')
  })
})
