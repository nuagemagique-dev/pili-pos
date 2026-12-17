// Operator-facing wording: the fiscal module is "FDM" in every language,
// never "boîte noire" / "black box" (campaign rule, 2026-12-17).
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vite-plus/test'

const root = join(import.meta.dirname, '..')

function files(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory()
      ? files(join(dir, e.name))
      : /\.(?:vue|ts)$/u.test(e.name)
        ? [join(dir, e.name)]
        : [],
  )
}

describe('vocabulary', () => {
  it('says FDM, never black box, in the UI and its tests', () => {
    for (const file of [...files(join(root, 'src')), ...files(join(root, 'e2e'))]) {
      expect(readFileSync(file, 'utf8'), file).not.toMatch(/bo[iî]te noire|black box|黑匣子|黑盒/iu)
    }
  })
})
