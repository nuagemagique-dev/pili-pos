/**
 * Format a price in eurocents as a Belgian-locale string with comma
 * separator: 1250 → "12,50". Used everywhere prices are displayed
 * in the POS UI.
 */
export function formatPrice(cents: number): string {
  const euros = cents / 100
  return euros.toLocaleString('fr-BE', {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  })
}

/** A net weight in grams, the way the ticket prints it: 278 → "0,278 kg". */
export function formatWeight(grams: number): string {
  const kilos = (grams / 1000).toLocaleString('fr-BE', {
    minimumFractionDigits: 3,
    maximumFractionDigits: 3,
  })
  return `${kilos} kg`
}

/**
 * UX Guide §7.5: Belgian 5-cent rounding, on cash only. An amount below
 * 5 cents is never rounded (POS description v2.2 ch. 7).
 */
export function round5(cents: number): number {
  if (Math.abs(cents) < 5) return cents
  return Math.round(cents / 5) * 5
}

/**
 * Format a euro amount (not cents) with comma separator.
 * Used by CheckoutView where amounts are already in euros.
 */
export function formatEuros(euros: number): string {
  return euros.toLocaleString('fr-BE', {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  })
}
