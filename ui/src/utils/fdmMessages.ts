// The messages for the FDM's error codes (certification manual §V),
// shown by the header indicator and wherever an FDM refusal is
// reported, in the user's language. The texts live in i18n-fdm.ts (fr,
// en, zh); the French ones are the dossier's §V table.

import type { AppLanguage } from './userLanguage'
import { fdmCodeMessages, fdmFallbackMessages, fdmPosMessages } from '../i18n-fdm'
import type { Messages } from '../i18n'

function inLanguage(table: Messages, language: AppLanguage): Record<string, string> {
  return Object.fromEntries(
    Object.entries(table).map(([code, texts]) => [code, texts[language] ?? texts.fr]),
  )
}

// UX Guide §8.3: human-readable FDM error messages, French.
// Covers every "showPos != NEVER" code listed in the SCE 2.0
// certification manual §V (mandatory and optional displays).
export const ERROR_MESSAGES: Record<string, string> = inLanguage(fdmCodeMessages, 'fr')

// Refusals detected by the POS itself, not codes of the FDM (so not
// part of the §V table), French.
export const POS_CHECK_MESSAGES: Record<string, string> = inLanguage(fdmPosMessages, 'fr')

// Refusals an FDM words without a code: module2 answers a missing or
// wrong bearer token with this bare message.
export const VENDOR_MESSAGES: Record<string, string> = {
  'Not a valid Token': 'UNAUTHORIZED',
}

// `FDM_ANSWER_PENDING|label=N|ticket=3|fdm=INTERNAL_ERROR|cause=...`:
// the code the FDM answered with, when it did answer.
const PENDING_WITH_CODE =
  /FDM_ANSWER_PENDING(?:\|(?!fdm=)[a-z]+=[^|]*)*\|fdm=(?<code>[A-Z][A-Z0-9_]*)/u

/** The FDM's code in a "request kept to send again" error, or null. */
export function pendingFdmCode(raw: string | null): string | null {
  return PENDING_WITH_CODE.exec(raw ?? '')?.groups?.code ?? null
}

/** The message of an FDM failure `raw` in `language` (French by default), or null for none. */
export function translateFdmError(raw: string | null, language: AppLanguage = 'fr'): string | null {
  if (raw === null || raw === '') return null
  const codes = inLanguage(fdmCodeMessages, language)
  const checks = inLanguage(fdmPosMessages, language)
  const fallback = inLanguage(fdmFallbackMessages, language)
  // What the FDM said first, then that the same request goes again.
  const said = pendingFdmCode(raw)
  const saidText = said === null ? undefined : (codes[said] ?? checks[said])
  if (saidText !== undefined) return `${saidText} ${checks.FDM_RETRY_SAME_REQUEST}`
  for (const [code, msg] of Object.entries(checks)) {
    if (raw.includes(code)) return msg
  }
  for (const [code, msg] of Object.entries(codes)) {
    if (raw.includes(code)) return msg
  }
  for (const [text, code] of Object.entries(VENDOR_MESSAGES)) {
    if (raw.includes(text)) return codes[code]
  }
  if (raw.includes('connect') || raw.includes('timeout')) return fallback.connection_lost
  // UX Guide §8.3: no raw technical jargon - generic fallback
  return fallback.other
}

/** [translateFdmError] in Chinese (the line under the French alert). */
export function translateFdmErrorZh(raw: string | null): string | null {
  return translateFdmError(raw, 'zh')
}

/** The FDM code in `raw`, for the technician (shown small). */
export function fdmCode(raw: string | null): string | null {
  if (raw === null || raw === '') return null
  const known = [...Object.keys(POS_CHECK_MESSAGES), ...Object.keys(ERROR_MESSAGES)]
  return known.find((code) => raw.includes(code)) ?? null
}
