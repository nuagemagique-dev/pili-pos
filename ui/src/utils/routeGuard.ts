// Every screen but the login one needs a logged-in operator. The engine
// refuses the commands anyway; this keeps an operator-less screen from
// showing (a stale hash after a restart, a lock while a screen was open).

/** The screens reachable with nobody logged in. */
export const PUBLIC_ROUTES: ReadonlySet<string> = new Set(['login'])

/** Where a navigation to `to` goes: on (true), or to the login screen. */
export function loginRedirect(
  to: string | null | undefined,
  loggedIn: boolean,
): true | { name: 'login' } {
  if (loggedIn || PUBLIC_ROUTES.has(String(to))) return true
  return { name: 'login' }
}
