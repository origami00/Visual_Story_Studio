// P0-06-PROJECT-CENTER · run from apps/desktop. Never open an actual project.
import assert from 'node:assert/strict'
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'
import { createServer, normalizePath } from 'vite'

const root = fileURLToPath(new URL('../', import.meta.url))
const evidence = process.env.VSS_CENTER_EVIDENCE_DIR
const edge = 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe'
const projectId = n => '11111111-2222-4333-8444-' + String(n).padStart(12, '0')
const projects = Array.from({ length: 28 }, (_, i) => ({
  id: projectId(i),
  title: i < 2 ? '渡口手记' : i === 26 ? 'ＡＢＣ · 远山' : '北方档案 ' + i,
  path: 'F:\\Synthetic\\分区' + i + '\\草稿\\' + '北方工作室'.repeat(i === 26 ? 20 : 1),
}))

const fixture = [
  "import { useState } from 'react'",
  "import { createRoot } from 'react-dom/client'",
  "import { ProjectCenter, recordProjectOpened } from './projectCenter'",
  "import './studio.css'",
  "window.markOpen = recordProjectOpened",
  "function Host() {",
  "  const [open, show] = useState(true)",
  "  return <div className='studio'><button onClick={() => show(true)}>进入项目中心</button>",
  "    {open && <ProjectCenter onOpen={id => { window.requested = id }} onClose={() => show(false)} />}",
  "  </div>",
  "}",
  "createRoot(document.getElementById('root')).render(<Host/>)",
].join('\n')
const server = await createServer({
  root, configFile: false, logLevel: 'error',
  server: { host: '127.0.0.1', port: 0, hmr: false, watch: null },
  plugins: [{ name: 'center-host', enforce: 'pre', load(id) {
    if (id === normalizePath(join(root, 'src/main.tsx'))) return fixture
  } }],
})
let browser
try {
  await server.listen()
  browser = await chromium.launch({ headless: true, executablePath: process.env.VSS_EDGE_PATH || (existsSync(edge) ? edge : undefined) })
  const page = await browser.newPage({ viewport: { width: 1152, height: 760 } })
  page.setDefaultTimeout(10000)
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  await page.addInitScript(projects => {
    window.calls = []
    window.__TAURI_INTERNALS__ = { invoke: async (command, args) => {
      window.calls.push([command, args])
      if (command === 'list_registered_projects') return { projects, invalidCount: 1 }
      if (command !== 'diagnose_project') throw Error('Unexpected ' + command)
      return new Promise(resolve => { window.respond = report => resolve({ ...report, projectId: args.projectId }) })
    } }
  }, projects)
  const snap = async name => {
    if (evidence) await page.screenshot({ path: join(evidence, name + '.png') })
  }
  const btn = name => page.getByRole('button', { name, exact: true })
  const center = page.getByRole('dialog', { name: '本机项目中心' })
  const search = center.getByRole('searchbox')
  const pick = n => center.locator('[data-project-id="' + projectId(n) + '"]')
  const visible = n => pick(n).waitFor()
  const open = async () => { await btn('进入项目中心').click(); await center.waitFor() }
  const scans = () => page.evaluate(() => window.calls.filter(([cmd]) => cmd === 'diagnose_project'))
  const respond = report => page.evaluate(report => window.respond(report), report)
  const good = { status: 'ok', schemaVersion: 6, fileCount: 18, databaseBytes: 1048576, totalBytes: 4194304,
    skippedCount: 0, truncated: false, message: '开发项目校验通过。' }
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  await center.waitFor()
  await visible(0)
  assert.equal(await page.evaluate(() => window.calls.length), 1)
  await search.fill('abc 分区26')
  await visible(26)
  assert.equal(await center.locator('[data-project-id]').count(), 1)
  await btn('固定项目').click()
  await btn('取消固定').waitFor()
  await btn('隐藏项目').click()
  await pick(26).waitFor({ state: 'detached' })
  await btn('已隐藏').click()
  await visible(26)
  await btn('恢复显示').click()
  await btn('已固定').click()
  await visible(26)
  await btn('打开项目').click()
  assert.equal(await page.evaluate(() => window.requested), projectId(26))
  await btn('最近打开').click()
  assert.equal(await center.locator('[data-project-id]').count(), 0)
  await page.evaluate(id => window.markOpen(id), projectId(26))
  await page.reload()
  await visible(26)
  await btn('最近打开').click()
  await visible(26)
  assert.deepEqual(await scans(), [])
  assert.doesNotMatch(await page.evaluate(() => JSON.stringify(localStorage)), /Synthetic|远山|草稿/)
  await btn('全部项目').click()
  await search.fill('渡口')
  await pick(1).click()
  await btn('诊断项目').click()
  assert.deepEqual(await scans(), [['diagnose_project', { projectId: projectId(1) }]])
  await pick(0).click()
  await respond(good)
  await btn('诊断项目').waitFor()
  assert.ok(!(await center.getByText(good.message).isVisible()))
  await pick(1).click()
  await center.getByText(good.message).waitFor()
  await snap('01-verified')
  await page.keyboard.press('Escape')
  await center.waitFor({ state: 'hidden' })
  await open()
  await visible(26)
  assert.deepEqual(errors, [])
  console.log('Project center · synthetic IPC, ID selection, visibility, successful open, storage and late diagnostics passed', browser.version())
} finally {
  await browser?.close()
  await server.close()
}
