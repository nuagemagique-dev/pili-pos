import type { PaperOutcome } from '../types'

const CAUSES: Record<string, string> = {
  paper_end: 'printer_paper_out',
  cover_open: 'printer_cover_open',
}

/**
 * What to tell the operator when a paper did not come out as it should:
 * the printer did not take it, or took it and then said it stopped
 * (`printerWarning`: codes, comma separated). Null when there is nothing
 * to say.
 */
export function paperProblem(
  t: (key: string, params?: Record<string, string>) => string,
  paper: PaperOutcome | null | undefined,
): string | null {
  if (!paper) return null
  if (!paper.printed) return t('paper_not_printed')
  if (paper.printerWarning === undefined) return null
  const why = paper.printerWarning
    .split(',')
    .map((code) => t(CAUSES[code.trim()] ?? 'paper_printer_error').toLowerCase())
    .join(', ')
  return t('paper_printer_stopped', { why })
}
