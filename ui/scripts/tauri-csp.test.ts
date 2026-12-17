// The webview's Content-Security-Policy (src-tauri/tauri.conf.json): set, strict,
// and compatible with what the UI loads (bundled scripts, fonts and images only,
// Tauri IPC as the only connection).
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vite-plus/test'

const root = join(import.meta.dirname, '..')
/** A field of a parsed JSON object (undefined when missing). */
function field(value: unknown, key: string): unknown {
  if (typeof value !== 'object' || value === null) return undefined
  const found: unknown = Reflect.get(value, key)
  return found
}
const conf: unknown = JSON.parse(readFileSync(join(root, '../src-tauri/tauri.conf.json'), 'utf8'))
const security = field(field(conf, 'app'), 'security')

function directives(csp: string): Map<string, string[]> {
  const map = new Map<string, string[]>()
  for (const part of csp.split(';')) {
    const [name, ...values] = part.trim().split(/\s+/u)
    if (name) map.set(name, values)
  }
  return map
}

function sources(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory()
      ? sources(join(dir, e.name))
      : /\.(?:vue|ts)$/u.test(e.name) && !e.name.endsWith('.test.ts')
        ? [join(dir, e.name)]
        : [],
  )
}

describe('tauri CSP', () => {
  for (const key of ['csp', 'devCsp']) {
    it(`${key} is set and strict`, () => {
      const csp = field(security, key)
      expect(typeof csp).toBe('string')
      const d = directives(String(csp))
      expect(d.get('default-src')).toEqual(["'self'"])
      expect(d.get('script-src')).toEqual(["'self'"])
      expect(d.get('object-src')).toEqual(["'none'"])
      expect(d.get('connect-src')).toEqual(expect.arrayContaining(['ipc:', 'http://ipc.localhost']))
      expect(String(csp)).not.toMatch(/unsafe-eval|\*/u)
    })
  }

  it('lets no remote host in the production policy', () => {
    expect(String(field(security, 'csp'))).not.toMatch(/localhost:|https?:\/\/(?!ipc\.localhost)/u)
  })

  it('matches the UI: no inline script, no v-html, no remote fetch', () => {
    const html = readFileSync(join(root, 'index.html'), 'utf8')
    expect(html).not.toMatch(/<script(?![^>]*\bsrc=)[^>]*>/u)
    for (const file of sources(join(root, 'src'))) {
      const text = readFileSync(file, 'utf8')
      expect(text, file).not.toMatch(/v-html|new Function|\beval\(|fetch\(|new WebSocket/u)
    }
  })
})
