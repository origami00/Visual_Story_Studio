// Renderer-only checks. Synthetic capabilities and acknowledgements exercise
// races that are deliberately difficult to reproduce with an OS file picker.
import assert from 'node:assert/strict'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'
import { createServer, preview } from 'vite'
import { chromiumExecutable } from './studio-native.mjs'

function fixture(size) {
  const id = () => crypto.randomUUID()
  const chapters = Array.from({ length: size }, (_, i) => ({
    id: id(), archived: false, updatedAt: 10, title: i === size - 1 ? '尾声'.repeat(50) : '第' + (i + 1) + '章',
    text: '合成交稿正文 ' + (i + 1),
  }))
  const byId = new Map(chapters.map(ch => [ch.id, ch]))
  const work = { id: id(), documentId: id(), title: '长篇'.repeat(48), revision: 4, updatedAt: 10, sectioned: true, chapters }
  const recent = { id: id(), title: '交稿演练', path: 'D:\\演练项目' }
  const pending = {}
  const flags = { path: 'D:\\' + '长路径\\'.repeat(55) + '交付' }
  const calls = []
  const tokens = new Set()
  const violations = []
  const listeners = new Map()
  let progress
  window.delivery = { flags, pending, calls, tokens, violations }
  async function wait(name) {
    if (flags.pause !== name) return
    flags.pause = ''
    await new Promise(resolve => { pending[name] = resolve })
    delete pending[name]
  }
  window.__TAURI_INTERNALS__ = {
    transformCallback(cb) { listeners.set(listeners.size + 1, cb); return listeners.size },
    unregisterCallback(key) { listeners.delete(key) },
    async invoke(command, args = {}) {
      if (command === 'plugin:event|listen') {
        if (args.event === 'vss:export-progress') progress = args.handler
        return args.handler
      }
      if (command === 'plugin:event|unlisten' || command === 'mark_editor_ready') return
      if (command === 'list_projects') return [recent]
      if (command === 'open_recent') return { ...recent, works: [work], drafts: [] }
      if (command === 'undo_candidate') return null
      calls.push(command)
      if (command === 'choose_export_directory') {
        if (!flags.path) return null
        const token = id()
        tokens.add(token)
        return { token, path: flags.path }
      }
      if (command === 'release_export_directory') {
        if (!tokens.delete(args.token)) violations.push('unknown release')
        return
      }
      if (command === 'cancel_export') { await wait('cancel'); return false }
      if (command === 'reveal_export') return
      if (!['preview_export', 'write_export'].includes(command)) throw Error(command)
      const { request, token } = args.input ?? args
      if (request.projectId !== recent.id || request.workId !== work.id || request.revision !== work.revision ||
          request.documentId !== work.documentId || Object.hasOwn(request, 'text') || Object.hasOwn(request, 'path') ||
          (token && !tokens.has(token))) violations.push('wrong request identity')
      const sourceHash = 'a'.repeat(64)
      const { split, fileStem } = request.options
      const stem = fileStem || '交付稿'
      const existingDigest = flags.conflict && token ? 'b'.repeat(64) : null
      if (command === 'write_export') {
        const { jobId, replaceDigest } = args.input
        if (!tokens.has(token) || replaceDigest !== existingDigest || args.input.sourceHash !== sourceHash)
          violations.push('wrong plan')
        listeners.get(progress)?.({ payload: { jobId, completed: 3, total: 3, message: '导出完成' } })
        await wait('write')
        if (flags.cancelled) throw Error('导出已取消。')
        const text = request.chapterIds.map(chapterId => byId.get(chapterId).text).join('\n\n')
        return {
          jobId, sourceHash, path: flags.path + '\\' + stem + '.txt', count: flags.badReceipt ? 2 : 1,
          bytes: new TextEncoder().encode(text).byteLength,
          recoveryPath: existingDigest ? flags.path + '\\.vss-export-recovery-' + '1'.repeat(32) + '.bak' : null,
        }
      }
      if (args.review) {
        const { chapterId, page } = args.review
        if (token !== null || args.review.sourceHash !== sourceHash) violations.push('review changed plan')
        await wait('read')
        return { chapterId, order: request.chapterIds.indexOf(chapterId) + 1, sourceHash, page: page ?? 1,
          pages: flags.badPage ? 0 : 1, text: byId.get(chapterId).text }
      }
      const width = Math.max(String(request.chapterIds.length).length, 3)
      const items = request.chapterIds.map(chapterId => {
        const chapter = byId.get(chapterId)
        return { chapterId, title: chapter.title, characters: chapter.text.replaceAll(' ', '').length }
      })
      await wait('plan')
      return { items, chapters: items.length, characters: items.reduce((s, row) => s + row.characters, 0),
        files: split ? items.map((item, i) => String(i + 1).padStart(width, '0') + '-' + item.title + '.txt') : [stem + '.txt'],
        group: split ? stem : null, sample: '开头 ' + stem, truncated: true, sourceHash, existingDigest, conflict: !!existingDigest }
    },
  }
}

const built = process.env.VSS_STUDIO_DIST === '1'
const root = fileURLToPath(new URL('../', import.meta.url))
const base = { root, configFile: false, envDir: false, logLevel: 'error' }
const local = { host: '127.0.0.1', port: 0, cors: false, open: false }
const server = built ? await preview({ ...base, preview: local })
  : await createServer({ ...base, server: { ...local, hmr: false, watch: null } })
const size = 10_000
let browser
try {
  if (!built) await server.listen()
  browser = await chromium.launch({ headless: true, executablePath: chromiumExecutable() })
  const page = await browser.newPage({ viewport: { width: 750, height: 510 } })
  page.setDefaultTimeout(30000)
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  await page.addInitScript(fixture, size)
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  await page.locator('button.recent').click()
  await page.getByTestId('open-export').click()
  const modal = page.getByRole('dialog', { name: '导出作品', exact: true })
  const button = name => modal.getByRole('button', { name, exact: true })
  const click = name => button(name).click()
  const checkbox = name => modal.getByRole('checkbox', { name, exact: true })
  const start = button('开始导出')
  const summary = modal.locator('[data-testid=export-summary][data-source-hash]')
  const file = modal.getByTestId('export-review-file')
  const content = modal.getByTestId('export-review-text')
  const order = modal.getByRole('textbox', { name: '交稿序号' })
  const settings = options => page.evaluate(options => { Object.assign(window.delivery.flags, options) }, options)
  const pending = name => page.waitForFunction(name => !!window.delivery.pending[name], name)
  const resume = name => page.evaluate(async name => {
    window.delivery.pending[name]()
    await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))
  }, name)
  const count = name => page.evaluate(name => window.delivery.calls.filter(c => c === name).length, name)
  const two = target => target.evaluate(el => { el.click(); el.click() })
  const snap = async name => {
    if (process.env.VSS_EXPORT_EVIDENCE_DIR)
      await page.screenshot({ path: join(process.env.VSS_EXPORT_EVIDENCE_DIR, name + '.png') })
  }
  await summary.waitFor()
  await checkbox('每章单独成文件').check()
  await summary.waitFor()
  assert.equal(await modal.getByTestId('export-files').locator('li').count(), 30)
  const stem = modal.getByRole('textbox', { name: '文件名', exact: true })
  await settings({ pause: 'plan' })
  await stem.fill('旧交付')
  await pending('plan')
  await stem.fill('新交付')
  await summary.waitFor()
  await resume('plan')
  assert.equal(await summary.getAttribute('data-group'), '新交付')
  await click('选择文件夹')
  await start.and(modal.locator(':enabled')).waitFor()
  await click('交稿核对')
  await content.waitFor()
  assert.equal(await modal.getByRole('option').count(), 30)
  const list = modal.getByRole('listbox')
  await order.fill('4')
  await order.dispatchEvent('compositionstart')
  await order.dispatchEvent('keydown', { key: 'Enter', isComposing: true, cancelable: true })
  await order.dispatchEvent('keydown', { key: 'Escape', keyCode: 229, cancelable: true })
  await start.evaluate(el => el.click())
  assert.equal(await count('write_export'), 0)
  assert.ok((await file.textContent()).includes('00001-'))
  await order.dispatchEvent('compositionend')
  await settings({ pause: 'read' })
  await order.press('Enter')
  await pending('read')
  assert.ok(await start.isDisabled())
  await list.press('End')
  await content.waitFor()
  await resume('read')
  assert.equal(await content.textContent(), '合成交稿正文 ' + size)
  assert.ok((await file.textContent()).startsWith('新交付\\10000-'))
  assert.equal(await modal.getByRole('option', { selected: true }).getAttribute('aria-posinset'), String(size))
  for (const el of [order, file, content, button('章末'), start, button('返回设置')]) {
    assert.ok(await el.evaluate(el => {
      const rect = el.getBoundingClientRect()
      return rect.top >= 0 && rect.left >= 0 && rect.bottom <= innerHeight && rect.right <= innerWidth &&
        el.contains(document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2))
    }), 'Control outside visible dialog: ' + await el.textContent())
  }
  assert.ok(await modal.evaluate(el => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight))
  await snap('review-large')
  await click('完整信息')
  assert.equal(await modal.locator('.export-review-destination').textContent(),
    '目标目录 · ' + await page.evaluate(() => window.delivery.flags.path))
  for (const part of [modal.locator('.export-review-meta h3'), file, modal.locator('.export-review-destination')])
    assert.ok(await part.evaluate(el => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight + 1))
  await click('收起信息')
  await settings({ pause: 'plan', path: 'E:\\独立交付' })
  await click('选择文件夹')
  await pending('plan')
  assert.ok(await start.isDisabled())
  assert.equal(await modal.getByRole('button', { name: '当前章节' }).count(), 0)
  assert.equal(await page.evaluate(() => window.delivery.tokens.size), 1)
  await resume('plan')
  assert.equal(await content.textContent(), '合成交稿正文 ' + size)
  await settings({ badPage: true })
  await click('章末')
  await modal.getByRole('alert').filter({ hasText: '核对片段' }).waitFor()
  assert.ok(await start.isDisabled())
  await settings({ badPage: false })
  await click('重新预览')
  await content.waitFor()
  await click('返回设置')
  await settings({ conflict: true })
  await checkbox('每章单独成文件').uncheck()
  const consent = checkbox('确认替换现有文件')
  await consent.check()
  await settings({ pause: 'write', badReceipt: true })
  await two(start)
  await pending('write')
  assert.equal(await count('write_export'), 1)
  assert.equal(await modal.getByText('导出完成', { exact: true }).count(), 0)
  await resume('write')
  await modal.getByRole('alert').filter({ hasText: '核对导出回执' }).waitFor()
  assert.ok(await modal.getByRole('alert').evaluate(el => {
    const r = el.getBoundingClientRect()
    return document.activeElement === el && el.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2))
  }))
  assert.ok(await start.isDisabled())
  assert.equal(await modal.getByRole('button', { name: '打开所在文件夹' }).count(), 0)
  assert.equal(await page.evaluate(() => localStorage.getItem('vss.writer.export.preferences.v1')), null)
  await snap('review-unconfirmed')
  await click('重新预览')
  await consent.waitFor()
  assert.ok(!await consent.isChecked())
  await consent.check()
  await settings({ badReceipt: false, pause: 'write', cancelled: true })
  await click('开始导出')
  await pending('write')
  await settings({ pause: 'cancel' })
  await two(button('取消导出'))
  await pending('cancel')
  assert.equal(await count('cancel_export'), 1)
  await resume('write')
  await modal.getByRole('alert').filter({ hasText: '导出已取消' }).waitFor()
  await consent.waitFor()
  assert.ok(!await consent.isChecked())
  await settings({ cancelled: false })
  await consent.check()
  await click('开始导出')
  await modal.getByRole('heading', { name: '导出完成' }).waitFor()
  await resume('cancel')
  assert.equal(await modal.getByRole('alert').count(), 0)
  assert.ok((await modal.locator('.export-receipt .export-path').textContent()).endsWith('\\新交付.txt'))
  assert.equal(await count('write_export'), 3)
  await click('关闭')
  assert.equal(await page.evaluate(() => window.delivery.tokens.size), 0)
  assert.deepEqual(await page.evaluate(() => window.delivery.violations), [])
  assert.ok(!await page.evaluate(() => /合成交稿正文|新交付|长路径/.test(JSON.stringify([localStorage, sessionStorage]))))
  assert.deepEqual(errors, [])
  console.log('Passed synthetic export review guards', size, built ? '(dist)' : '(source)')
} finally {
  await browser?.close()
  await server.close()
}
