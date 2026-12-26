import type { ExtraLabel } from '../api/ipc'

/** The name of an extra in the language of the screen, else its French one. */
export function extraName(extra: ExtraLabel, language: string): string {
  const names: Record<string, string> = { zh: extra.name_zh, en: extra.name_en }
  return names[language] || extra.name
}
