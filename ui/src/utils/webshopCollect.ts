// Encaisser carte on the linked terminal (online orders): what the card
// payments already approved for the order leave to do.

export type TerminalCollectStep =
  /** Ask the terminal for what is left. */
  | { kind: 'charge'; cents: number }
  /** The approved payments are the total: hand over with them. */
  | { kind: 'handover' }
  /** More was approved than the order costs: the sale cannot use them all. */
  | { kind: 'overpaid'; paidCents: number; totalCents: number }

/** The next step, from the approved unused card payments and the order total. */
export function terminalCollectStep(paidCents: number, totalCents: number): TerminalCollectStep {
  if (paidCents > totalCents) return { kind: 'overpaid', paidCents, totalCents }
  if (paidCents < totalCents) return { kind: 'charge', cents: totalCents - paidCents }
  return { kind: 'handover' }
}
