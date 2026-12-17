import { describe, expect, it } from 'vite-plus/test'
import { loginRedirect } from './routeGuard'

describe('loginRedirect', () => {
  it('sends an operator-less navigation to the login screen', () => {
    for (const to of ['settings', 'reports', 'checkout', 'order', 'tables', 'menu-editor']) {
      expect(loginRedirect(to, false)).toEqual({ name: 'login' })
    }
  })
  it('lets the login screen and a logged-in operator through', () => {
    expect(loginRedirect('login', false)).toBe(true)
    expect(loginRedirect('settings', true)).toBe(true)
  })
  it('treats an unnamed route as private', () => {
    expect(loginRedirect(undefined, false)).toEqual({ name: 'login' })
  })
})
