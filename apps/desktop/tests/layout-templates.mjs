// P1-08-LAYOUT · Run from apps/desktop with node tests/layout-templates.mjs.
// Replace only the Vite entry. The real workspace and controlled manuscript run
// in an isolated browser context without Tauri, native storage or a user project.
import assert from 'node:assert/strict'
import { existsSync } from 'node:fs'
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'
import { createServer, normalizePath } from 'vite'

const root = fileURLToPath(new URL('../', import.meta.url))
const evidence = process.env.VSS_LAYOUT_EVIDENCE_DIR
const edge = 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe'
const fixture = `
  import { useRef, useState } from 'react'
  import { createRoot } from 'react-dom/client'
  import { Desk } from './Desk'
  import { Manuscript } from './Manuscript'
  import './studio.css'
  const noop = () => {}
  const history = { handled: noop, reportVisible: noop }
  const projectId = '00000001-0000-4000-8000-000000000000'
  const otherProject = '00000005-0000-4000-8000-000000000000'
  const slot = {
    role: 'reference',
    target: {
      workId: '00000002-0000-4000-8000-000000000000',
      documentId: '00000003-0000-4000-8000-000000000000',
      chapterId: '00000004-0000-4000-8000-000000000000',
    },
  }
  window.testSlots = [slot]
  window.testRestores = []
  function Workspace() {
    const [value, setValue] = useState('')
    const [busy, setBusy] = useState(false)
    const field = useRef(null)
    const taskWindows = {
      projectId: new URLSearchParams(location.search).has('other') ? otherProject : projectId,
      capture: async () => structuredClone(window.testSlots),
      restore: async next => {
        setBusy(true)
        try {
          await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
          window.testRestores.push(next)
          if (window.archivedTask) throw new Error('布局引用的章节已归档。')
          window.testSlots = next
        } finally { setBusy(false) }
      },
    }
    function render(kind, id, toolbar) {
      if (toolbar) return null
      if (kind !== 'script') return null
      return <Manuscript id="synthetic" view={1} fontSize={16} value={value} field={field}
        onChange={setValue} onComposition={noop} onCursor={noop} />
    }
    return <div className="studio">
      <Desk focus={false} blocked={busy} resetKey={0} history={history} render={render} taskWindows={taskWindows}/>
    </div>
  }
  createRoot(document.getElementById('root')).render(<Workspace/>)
`
const server = await createServer({
  root, configFile: false, logLevel: 'error',
  server: { host: '127.0.0.1', port: 0, hmr: false, watch: null },
  plugins: [{
    name: 'layout-fixture', enforce: 'pre',
    load(id) {
      if (id === normalizePath(join(root, 'src/main.tsx'))) return fixture
    },
  }],
})

let browser
try {
  await server.listen()
  browser = await chromium.launch({
    headless: true,
    executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH || process.env.VSS_EDGE_PATH || (existsSync(edge) ? edge : undefined),
  })
  const wide = { width: 1280, height: 800 }
  const page = await browser.newPage({ viewport: wide })
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  page.setDefaultTimeout(8000)
  const role = (role, name) => page.getByRole(role, { name, exact: true })
  const button = name => role('button', name)
  const dialog = role('dialog', '布局模板')
  const editor = role('textbox', '正文')
  const divider = role('separator', '调整左右区域宽度').first()
  const width = () => divider.getAttribute('aria-valuenow')
  const saved = '我的分栏'
  const draft = '潮声渐近，灯还亮着。\n\n这行字尚未保存。'
  const standard = ['properties', 'script', 'tree']

  async function snap(name) {
    if (!evidence) return
    await mkdir(evidence, { recursive: true })
    await page.screenshot({ path: join(evidence, name + '.png') })
  }
  async function panes(expected) {
    await page.waitForFunction(kinds => {
      const visible = [...document.querySelectorAll('.desk-area:not([hidden])')]
      return visible.map(node => node.dataset.kind).sort().join() === kinds
    }, expected.join())
  }
  async function open(keyboard = false) {
    if (keyboard) await editor.press('Shift+F10')
    else await button('正文区域操作').click()
    await role('menuitem', '布局模板').click()
    await dialog.waitFor()
  }
  async function switchTo(name) {
    await button(name).click()
    await button('应用布局').click()
    await button('确认切换').click()
    await dialog.waitFor({ state: 'hidden' })
    await page.waitForFunction(() => document.activeElement?.matches('textarea.prose'))
  }
  async function markDraft() {
    await editor.fill(draft)
    await editor.evaluate(area => area.setSelectionRange(2, 7, 'backward'))
    const original = await editor.elementHandle()
    return async () => {
      const state = await editor.evaluate((area, before) => [
        area === before, area.value, area.selectionStart, area.selectionEnd, area.selectionDirection,
      ], original)
      assert.deepEqual(state, [true, draft, 2, 7, 'backward'])
      assert.equal(await page.evaluate(() => JSON.stringify(localStorage).includes('这行字尚未保存')), false)
    }
  }

  const url = 'http://127.0.0.1:' + server.httpServer.address().port
  await page.goto(url, { waitUntil: 'domcontentloaded' })
  await panes(standard)
  const initialWidth = await width()
  await divider.press('Shift+ArrowRight')
  const adjustedWidth = await width()
  assert.notEqual(adjustedWidth, initialWidth)
  let verifyDraft = await markDraft()

  // UI-AT-09: a named copy preserves the adjusted geometry without changing the preset.
  await open(true)
  await dialog.getByLabel('模板名称', { exact: true }).fill(saved)
  await button('保存当前布局').click()
  await button(saved).waitFor()
  await button('对照写作').click()
  await button('应用布局').click()
  await button('确认切换').waitFor()
  await snap('01-confirm')
  await button('取消').click()
  await button('应用布局').waitFor()
  await page.keyboard.press('Escape')
  await dialog.waitFor({ state: 'hidden' })
  await panes(standard)
  assert.equal(await width(), adjustedWidth)
  await verifyDraft()

  // UI-AT-07: accepting removes side panes only. Undo restores the whole layout.
  await open()
  await switchTo('对照写作')
  await panes(['preview', 'script'])
  await verifyDraft()
  await open()
  await switchTo('上次布局')
  await panes(standard)
  assert.equal(await width(), adjustedWidth)
  await verifyDraft()

  await page.setViewportSize({ width: 580, height: 640 })
  await panes(['script'])
  await verifyDraft()
  await open()
  await snap('02-narrow')
  await switchTo('版本回看')
  await page.setViewportSize(wide)
  await panes(['history', 'script'])
  await verifyDraft()
  await open()
  await switchTo('标准写作')
  await panes(standard)
  assert.equal(await width(), initialWidth)
  await verifyDraft()
  await open()
  await switchTo('对照写作')
  await panes(['preview', 'script'])
  await verifyDraft()

  // Only layout settings survive reload. This fixture has no manuscript persistence.
  await page.reload()
  await panes(['preview', 'script'])
  assert.equal(await editor.inputValue(), '')
  verifyDraft = await markDraft()
  await open()
  await switchTo(saved)
  await panes(standard)
  assert.equal(await width(), adjustedWidth)
  await verifyDraft()
  await snap('03-restored')

  // A double click must not accept a confirmation that just appeared.
  await button('布局模板').click()
  await button('对照写作').click()
  await button('应用布局').dblclick()
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
  assert.ok(await dialog.isVisible())
  await panes(standard)
  if (await button('确认切换').isVisible()) await button('取消').click()
  await button(saved).click()
  await button('删除模板').click()
  await button('取消').click()
  await button(saved).waitFor()
  await button('删除模板').click()
  await button('确认删除').click()
  await button(saved).waitFor({ state: 'detached' })
  await page.keyboard.press('Escape')
  await dialog.waitFor({ state: 'hidden' })
  await verifyDraft()

  // Refusing a write must leave the old layout, editor and saved preferences untouched.
  await open()
  await button('对照写作').click()
  await button('应用布局').click()
  const before = await page.evaluate(() => {
    const previous = Storage.prototype.setItem
    Storage.prototype.setItem = function (...args) {
      Storage.prototype.setItem = previous
      throw new DOMException('Storage full', 'QuotaExceededError')
    }
    return JSON.stringify(localStorage)
  })
  await button('确认切换').click()
  await dialog.getByRole('alert').waitFor()
  await panes(standard)
  assert.equal(await page.evaluate(() => JSON.stringify(localStorage)), before)
  await button('确认切换').click()
  await dialog.waitFor({ state: 'hidden' })
  await panes(['preview', 'script'])
  await verifyDraft()
  await page.reload()
  await panes(['preview', 'script'])
  await open()
  assert.equal(await button(saved).count(), 0)
  const input = dialog.getByLabel('模板名称', { exact: true })
  await input.fill('夜写')
  await input.dispatchEvent('keydown', { key: 'Enter', isComposing: true, bubbles: true })
  await page.keyboard.press('Tab')
  assert.equal(await button('夜写').count(), 0)
  await input.fill(' 标准写作 ')
  await input.press('Enter')
  await dialog.getByRole('alert').waitFor()
  assert.equal(await button('标准写作').count(), 1)
  await input.fill('夜写')
  await input.press('Enter')
  await button('夜写').waitFor()

  // On a small, light-themed desktop all confirmation actions stay reachable.
  await page.setViewportSize({ width: 420, height: 440 })
  await page.locator('.studio').evaluate(el => el.setAttribute('data-theme', 'light'))
  await button('标准写作').click()
  await button('应用布局').click()
  await button('确认切换').waitFor()
  await snap('07-small-light')
  const notice = await dialog.getByText(/窗口较小/).boundingBox()
  const controls = await dialog.locator('.lt-actions').boundingBox()
  assert.ok(notice && controls && notice.y + notice.height <= controls.y, 'visibility note behind action bar')
  for (const label of ['确认切换', '取消']) {
    const box = await button(label).boundingBox()
    assert.ok(box && box.x >= 0 && box.y >= 0 && box.x + box.width <= 420 && box.y + box.height <= 440)
  }
  await button('取消').click()
  await page.keyboard.press('Escape')
  await dialog.waitFor({ state: 'hidden' })
  await page.setViewportSize(wide)
  await panes(['preview', 'script'])
  verifyDraft = await markDraft()

  // An actual pointer drag moves the reference next to another edge without remounting.
  const reference = page.locator('[data-kind=preview]')
  const grip = await button('拖动对照阅读区域').boundingBox()
  const body = await page.locator('[data-kind=script]').boundingBox()
  assert.ok(grip && body)
  await page.mouse.move(grip.x + grip.width / 2, grip.y + grip.height / 2)
  await page.mouse.down()
  await page.mouse.move(body.x + body.width / 2, body.y + body.height - 32, { steps: 12 })
  await page.getByText('移动到「正文」下方', { exact: true }).waitFor()
  await page.mouse.up()
  let position = await reference.boundingBox()
  assert.ok(position && position.y > body.y + 120)
  await verifyDraft()

  // A keyboard user can choose a target edge and select the type of a new pane.
  await button('拖动对照阅读区域').press('Enter')
  await role('menuitem', '正文').press('Enter')
  await role('menuitem', '右侧').press('Enter')
  position = await reference.boundingBox()
  assert.ok(position && position.x > body.x + 120)
  await button('对照阅读区域操作').press('Enter')
  await role('menuitem', '拆分并选择面板').press('Enter')
  await role('menuitem', '版本历史').press('Enter')
  await role('menuitem', '在下方打开').press('Enter')
  await panes(['history', 'preview', 'script'])
  await page.setViewportSize({ width: 540, height: 640 })
  await panes(['script'])
  await button('收纳区域').press('Enter')
  await role('menuitem', '版本历史').press('Enter')
  await panes(['history'])
  await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === '版本历史区域操作')
  await button('还原区域').press('Enter')
  await panes(['script'])
  await page.setViewportSize(wide)
  await panes(['history', 'preview', 'script'])
  await verifyDraft()

  // Task layouts support opt-in native capture, empty sets, and failures after preflight.
  const task = '资料核对'
  const single = '仅主窗口'
  await open()
  await dialog.getByLabel('模板名称', { exact: true }).fill(task)
  await dialog.getByLabel('连同本项目辅助窗口').check()
  await button('保存当前布局').click()
  await button(task).waitFor()
  await page.evaluate(() => { window.testSlots = [] })
  await dialog.getByLabel('模板名称', { exact: true }).fill(single)
  await dialog.getByLabel('连同本项目辅助窗口').check()
  await button('保存当前布局').click()
  await button(single).waitFor()
  await button('对照写作').click()
  await button('应用布局').click()
  await button('确认切换').click()
  await panes(['preview', 'script'])
  await open()
  const previousLayout = await page.evaluate(() => localStorage.getItem('vss.writer.areas.v2'))
  await page.evaluate(() => { window.archivedTask = true })
  await button(task).click()
  await button('应用布局').click()
  await button('确认切换').click()
  await dialog.getByRole('alert').getByText('布局引用的章节已归档。').waitFor()
  await panes(['preview', 'script'])
  await verifyDraft()
  assert.equal(await page.evaluate(() => localStorage.getItem('vss.writer.areas.v2')), previousLayout)
  await page.evaluate(() => { window.archivedTask = false })
  await button('确认切换').click()
  await panes(['history', 'preview', 'script'])
  assert.equal(await page.evaluate(() => window.testSlots.length), 1)
  await open()
  await switchTo(single)
  assert.equal(await page.evaluate(() => window.testSlots.length), 0)
  assert.equal(await page.evaluate(() => window.testRestores.length), 3)
  await verifyDraft()
  await page.goto(url + '/?other', { waitUntil: 'domcontentloaded' })
  await panes(['history', 'preview', 'script'])
  await open()
  assert.equal(await button(task).count(), 0)
  assert.equal(await button(single).count(), 0)
  await page.evaluate(() => { localStorage.setItem('vss.writer.areas.v2', '{broken') })
  await page.reload({ waitUntil: 'domcontentloaded' })
  await panes(standard)
  await open()
  await dialog.getByRole('alert').waitFor()
  await button('版本回看').click()
  await button('在此窗口应用').click()
  await button('确认切换').click()
  await panes(['history', 'script'])
  assert.equal(await page.evaluate(() => localStorage.getItem('vss.writer.areas.v2')), '{broken')
  assert.deepEqual(errors, [])
  console.log('P1-08-LAYOUT · UI-AT-07/09, pointer docking, pane selection, projected shelf, scoped task layouts and corrupt fallback passed ·', browser.version())
} finally {
  await browser?.close()
  await server.close()
}
