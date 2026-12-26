import { describe, expect, it } from 'vite-plus/test'
import { paperProblem } from './paperOutcome'

const t = (key: string, params?: Record<string, string>) => (params ? `${key}(${params.why})` : key)

describe('paperProblem', () => {
  it('says nothing of a paper that came out, or of no paper', () => {
    expect(paperProblem(t, { printed: true })).toBeNull()
    expect(paperProblem(t, null)).toBeNull()
  })

  it('says the printer did not take it', () => {
    expect(paperProblem(t, { printed: false })).toBe('paper_not_printed')
  })

  it('says why the printer stopped', () => {
    const stopped = (printerWarning: string) => paperProblem(t, { printed: true, printerWarning })
    expect(stopped('paper_end')).toBe('paper_printer_stopped(printer_paper_out)')
    expect(stopped('cover_open, error')).toBe(
      'paper_printer_stopped(printer_cover_open, paper_printer_error)',
    )
  })
})
