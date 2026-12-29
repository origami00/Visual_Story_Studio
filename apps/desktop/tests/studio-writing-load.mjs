// Simulate optional module delivery and close refusals. Keep the actual
// writer, SQLite database, search session and checkpoint lifecycle intact.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

const recovery = /\/PendingDrafts(?:-[\w-]+\.js|\.tsx)(?:\?|$)/u

async function draftFixture(page, request, commands) {
  const button = name => page.getByRole('button', { name, exact: true })
  const area = page.locator('textarea.prose')
  const [{ id: projectId }] = (await request('list_projects', {})).value
  async function call(command, args = {}) {
    const r = await request(command, { projectId, ...args })
    assert.equal(r.error, undefined, command + ' ' + r.error)
    return r.value
  }
  const gate = page.getByRole('dialog', { name: '待恢复草稿', exact: true })
  const writes = () => commands.filter(c => ['stage_checkpoint', 'save_document', 'resolve_draft',
    'stage_creative_draft', 'save_screenplay', 'resolve_creative_draft'].includes(c))
  const checkLocked = async () => {
    const before = await area.inputValue()
    const original = writes()
    await area.evaluate(el => el.focus())
    await page.keyboard.insertText('不应写入的字')
    await page.keyboard.press('Control+s')
    await page.keyboard.press('Control+g')
    assert.equal(await area.evaluate(el => document.activeElement === el), false)
    assert.equal(await area.inputValue(), before)
    assert.deepEqual(writes(), original)
  }
  const stage = async draft => {
    const chapterId = await area.getAttribute('data-document')
    const work = (await call('refresh_project')).works.find(w => w.chapters.some(c => c.id === chapterId))
    await call('stage_checkpoint', { request: { projectId, documentId: work.documentId, chapterId,
      expectedRevision: work.revision, text: draft, commandId: randomUUID() } })
    return { chapterId, work }
  }
  return { projectId, button, area, call, stage, gate, writes, checkLocked }
}

function refuseNextClose(page, action) {
  return page.evaluate(action => {
    const invoke = window.__TAURI_INTERNALS__.invoke
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command !== action) return invoke(command, args)
      window.__TAURI_INTERNALS__.invoke = invoke
      throw new Error('PROJECT_BUSY')
    }
  }, action)
}

await runStudio(async ({ page, request, open, commands }) => {
  const { button, area, call, stage, gate, writes, checkLocked } = await draftFixture(page, request, commands)
  const location = /\/prepareLocation(?:-[\w-]+\.js|\.ts)(?:\?|$)/u
  const urls = await page.evaluate(() => performance.getEntriesByType('resource').map(e => e.name))
  assert.deepEqual(urls.filter(url => recovery.test(url) || location.test(url)), [])
  const text = '入夜以后，海边的雾散了。'
  await area.fill(text)
  await area.press('Control+s')
  await page.locator('.save-state.clean').waitFor()
  // A packaged WebView can retry a failed module preload as a normal import.
  // Keep the fault in place for the operation, independent of request count.
  await page.route(location, route => route.abort('failed'))
  await button('视图').click()
  await page.getByRole('menuitem', { name: '项目搜索与引用', exact: true }).click()
  await page.getByLabel('查找文字', { exact: true }).fill('海边的雾')
  await page.getByLabel('类型', { exact: true }).selectOption('text')
  await button('搜索').click()
  await page.getByRole('list', { name: '搜索结果' }).getByRole('button').click()
  await button('打开准确命中').click()
  await page.getByRole('alert').filter({ hasText: '无法加载搜索定位工具' }).first().waitFor()
  assert.equal(await area.inputValue(), text)
  await page.keyboard.press('Escape')
  await page.locator('dialog[open]').waitFor({ state: 'detached' })
  await page.unroute(location)
  const draft = text + '\r\n终于看清了对面的人。'
  const { chapterId, work } = await stage(draft)
  const before = await call('refresh_project')
  assert.deepEqual(before.drafts.map(d => d.text), [draft])
  const original = writes()
  let release
  const hold = new Promise(resolve => { release = resolve })
  await page.route(recovery, async route => { await hold; await route.abort('failed') })
  try {
    await open()
    await gate.getByRole('status').waitFor()
    await checkLocked()
    assert.equal(await area.evaluate(el => !!el.closest('[inert]') && el.readOnly), true)
    assert.deepEqual(writes(), original)
  } finally { release() }
  await gate.getByRole('alert').filter({ hasText: '无法加载草稿对照' }).waitFor()
  await button('稍后处理并返回项目库').click()
  await page.locator('button.recent').waitFor()
  assert.deepEqual(writes(), original)

  // A failed import must not trap an author whose first OS close is refused.
  await open()
  await gate.getByRole('alert').filter({ hasText: '无法加载草稿对照' }).waitFor()
  assert.deepEqual(await call('refresh_project'), before)
  await refuseNextClose(page, 'confirm_close')
  await page.evaluate(() => window.synthetic.close())
  await gate.getByRole('alert').filter({ hasText: '项目正被占用' }).waitFor()
  assert.equal(await page.evaluate(() => window.synthetic.closed), false)
  await checkLocked()
  await page.evaluate(() => window.synthetic.close())
  await page.waitForFunction(() => window.synthetic.closed)
  assert.deepEqual(writes(), original)
  await page.unroute(recovery)

  await open()
  await page.getByTestId('recovery-dialog').waitFor()
  assert.deepEqual(await call('refresh_project'), before)
  await page.getByTestId('recovery-use').click()
  await page.getByTestId('recovery-confirm').click()
  await page.getByTestId('recovery-dialog').waitFor({ state: 'detached' })
  await area.click()
  assert.ok(await area.isEditable())
  assert.equal(await area.inputValue(), draft.replace('\r\n', '\n'))
  const after = await call('refresh_project')
  assert.deepEqual(after.drafts, [])
  assert.equal(after.works.find(w => w.documentId === work.documentId).chapters.find(c => c.id === chapterId).text, draft)
  console.log('Passed unavailable search navigation, recovery load failure, safe leave, close retry and recovery on restart')
}, { timeoutMs: 25000 })

// Start with a fresh renderer and project so a previous import cannot turn
// the pending-module test into a test of an already cached recovery dialog.
await runStudio(async ({ page, request, open, commands }) => {
  const { projectId, button, area, call, stage, gate, writes, checkLocked } = await draftFixture(page, request, commands)
  const draft = '灯下，𠮷野。\r\n雨停了。'
  const { chapterId, work } = await stage(draft)
  const script = await call('create_screenplay', { workId: work.id, title: '夜航', commandId: randomUUID() })
  const heading = '内景 海边 清晨'
  const lines = script.lines.map((line, index) => index ? line : { ...line, text: heading })
  await call('stage_creative_draft', { request: { projectId, commandId: randomUUID(),
    body: { kind: 'screenplay', workId: work.id, documentId: script.documentId, expectedRevision: script.revision, lines },
  } })
  const before = await call('refresh_project')
  assert.deepEqual(before.drafts.map(d => d.text), [draft])
  assert.deepEqual(before.creativeDrafts.map(d => d.body.lines), [lines])
  const original = writes()
  const recent = page.locator('button.recent').filter({ hasText: '合成事件项目' })
  let release
  const hold = new Promise(resolve => { release = resolve })
  // Resume through runStudio's same-origin check.
  await page.route(recovery, async route => { await hold; await route.fallback() })
  try {
    const [pending] = await Promise.all([page.waitForRequest(recovery), open()])
    await gate.getByRole('status').waitFor()
    const later = gate.getByRole('button', { name: '稍后处理并返回项目库', disabled: false })
    await later.waitFor()
    await refuseNextClose(page, 'close_project')
    await page.keyboard.press('Escape')
    await gate.getByRole('alert').filter({ hasText: '项目正被占用' }).waitFor()
    await checkLocked()
    await later.click()
    await recent.waitFor()
    release()
    // Wait for the very same module and its imports to finish evaluating,
    // then let the renderer paint. Do not rely on a network or timer delay.
    assert.equal(new URL(pending.url()).origin, new URL(page.url()).origin)
    await page.evaluate(async url => {
      await import(url)
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
    }, pending.url())
    assert.equal(await page.getByRole('dialog').count(), 0)
    assert.deepEqual(writes(), original)
  } finally {
    release()
    await page.unroute(recovery)
  }

  // Reopen without a page reload. Resolving the manuscript must leave the
  // screenplay pending and keep the editor locked until it too is resolved.
  await recent.click()
  const manuscript = page.getByTestId('recovery-dialog')
  await manuscript.waitFor()
  assert.deepEqual(await call('refresh_project'), before)
  await checkLocked()
  await manuscript.getByTestId('recovery-use').click()
  await manuscript.getByTestId('recovery-confirm').click()
  const creative = page.getByRole('dialog', { name: '发现未提交的恢复草稿', exact: true })
  await creative.getByText(heading, { exact: false }).waitFor()
  await checkLocked()
  const middle = await call('refresh_project')
  assert.deepEqual(middle.drafts, [])
  assert.deepEqual(middle.creativeDrafts, before.creativeDrafts)
  const restored = middle.works.find(w => w.documentId === work.documentId)
  assert.equal(restored.revision, work.revision + 1)
  assert.equal(restored.chapters.find(c => c.id === chapterId).text, draft)
  await button('追加恢复').click()
  await creative.waitFor({ state: 'detached' })
  assert.equal(await area.inputValue(), draft.replace('\r\n', '\n'))
  const after = await call('refresh_project')
  assert.deepEqual(after.drafts, [])
  assert.deepEqual(after.creativeDrafts, [])
  assert.deepEqual(after.works, middle.works)
  const saved = await call('open_screenplay', { documentId: script.documentId })
  assert.equal(saved.revision, script.revision + 1)
  assert.equal(saved.lines[0].text, heading)

  await area.click()
  await page.keyboard.press('Control+End')
  await page.keyboard.insertText('船来了。')
  await area.press('Control+s')
  await page.getByText('正文已保存到项目目录。', { exact: true }).waitFor()
  const continued = (await call('refresh_project')).works.find(w => w.documentId === work.documentId)
  assert.equal(continued.chapters.find(c => c.id === chapterId).text, draft + '船来了。')
  console.log('Passed pending Escape refusal, late import after leaving, manuscript then screenplay recovery and continued editing')
}, { timeoutMs: 25000 })
