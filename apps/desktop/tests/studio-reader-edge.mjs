// Cross the editor/reader boundary with real disposable SQLite data. Only the
// module response and project refresh are delayed, never a fabricated receipt.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

let pending
await runStudio(async ({page, request, open, commands}) => {
  const [{id:projectId}] = (await request('list_projects', {})).value
  const call = async (command, args = {}) => {
    const reply = await request(command, {projectId, ...args})
    assert.equal(reply.error, undefined, command + ' ' + reply.error)
    return reply.value
  }
  const area = page.locator('[data-kind=script] textarea.prose')
  const first = await area.getAttribute('data-document')
  let work = (await call('refresh_project')).works.find(w => w.chapters.some(c => c.id === first))
  const {documentId} = work
  const disk = async () => (await call('refresh_project')).works.find(w => w.documentId === documentId)
  const create = async (chapterId, text) => {
    const added = await call('edit_chapters', {documentId, chapterId, expectedRevision:work.revision,
      commandId:randomUUID(), action:{kind:'create', title:work.chapters[0].title}})
    work = added.work
    work.revision = await call('save_document', {request:{projectId, documentId, chapterId:added.selectedId,
      text, expectedRevision:work.revision, commandId:randomUUID()}})
    return added.selectedId
  }
  const line = '𠮷e\u0301🇨🇳'
  const raw = line + '\r\n\r' + line + '\n'
  const second = await create(first, raw)
  const third = await create(second, '草稿原文。\n'.repeat(80))
  await open()
  const stable = () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
  const button = name => page.getByRole('button', {name, exact:true})
  const read = button('阅读作品')
  const edit = button('主阅读区回正文修改')
  const view = page.locator('[data-kind=script] .reader-scroll')
  const jump = page.locator('select[aria-label="主阅读区跳转章节"]')
  const mode = page.locator('select[aria-label="主阅读区模式"]')
  const article = id => view.locator('[data-reader-id="' + id + '"]')
  const focus = async (id, start, end = start) => {
    await page.waitForFunction(id => {
      const el = document.activeElement
      return el?.matches('textarea.prose') && !el.readOnly && el.dataset.document === id
    }, id)
    await stable()
    assert.deepEqual(await area.evaluate(a => [a.selectionStart, a.selectionEnd]), [start, end])
  }
  const refreshes = () => commands.filter(c => c === 'refresh_project').length

  // A first open may be cancelled before the source or packaged chunk loads.
  const chunk = /\/ContinuousReader(?:-[^/]+)?\.(?:tsx|js)(?:\?.*)?$/
  const loading = Promise.withResolvers()
  await page.route(chunk, async route => { await loading.promise; await route.continue() }, {times:1})
  await area.fill('作者原文。')
  await area.evaluate(a => a.setSelectionRange(1, 2))
  try {
    await read.click()
    await page.getByText('正在打开阅读区…', {exact:true}).waitFor()
    await button('返回写作').click()
    const response = page.waitForResponse(chunk)
    loading.resolve()
    assert.ok((await response).ok())
  } finally { loading.resolve() }
  await focus(first, 1, 2)
  assert.equal((await disk()).chapters[0].text, '作者原文。')
  assert.equal(await view.count(), 0)
  await read.click()
  await view.waitFor()
  await mode.selectOption('continuous')
  await jump.selectOption(second)
  await stable()
  console.log('PASS dismissal during first reader load preserves editor position and permits re-entry')

  const select = async (start, end) => article(second).evaluate((a, [start, end]) => {
    a.parentElement.focus({preventScroll:true})
    const text = a.querySelector('p').firstChild
    getSelection().setBaseAndExtent(text, start, text, end)
  }, [start, end])
  const before = refreshes()
  await article(second).evaluate(a => {
    getSelection().setBaseAndExtent(a.querySelector('h3').firstChild, 0, a.querySelector('p').firstChild, 2)
  })
  await edit.click()
  await page.getByText(/不要包含章名/).waitFor()
  for (const edge of [1, 3, 6]) { // Half a surrogate, combining mark, flag pair.
    await select(0, edge)
    await edit.click()
    await page.getByText(/选区边界在组合字符/).waitFor()
  }
  assert.equal(refreshes(), before)
  console.log('PASS heading and split grapheme selections never start a navigation')

  // Model a queued change after the stage became inert. In continuous mode
  // the old article stays mounted, so a check for a connected node is insufficient.
  for (const [control, value] of [[jump, third], [mode, 'chapter']]) {
    await jump.selectOption(second)
    await stable()
    await select(0, 2)
    const origin = await article(second).elementHandle()
    const delay = pending = Promise.withResolvers()
    const initial = refreshes()
    try {
      await edit.click()
      await page.locator('.stage[inert]').waitFor()
      await control.evaluate((el, id) => {
        el.value = id
        el.dispatchEvent(new Event('change', {bubbles:true}))
      }, value)
      await stable()
      assert.equal(await control.inputValue(), value)
      assert.ok(await origin.evaluate(el => el.isConnected))
      await page.evaluate(() => window.synthetic.close())
    } finally {
      delay.resolve()
      pending = undefined
    }
    await page.locator('.stage:not([inert])').waitFor()
    await page.getByText(/阅读区已切换/).first().waitFor()
    await page.getByText(/操作尚未完成，窗口已保留/).waitFor()
    assert.equal(await page.evaluate(() => window.synthetic.closed), false)
    assert.equal(await area.getAttribute('data-document'), first)
    assert.equal(refreshes(), initial + 1)
    assert.ok(await view.isVisible())
  }
  console.log('PASS pending chapter and mode changes reject late navigation and keep the window open')

  // An element range disregards the heading and includes the LF for the empty
  // middle paragraph. A final <br> represents a caret at the exact editor end.
  await article(second).evaluate(a => getSelection().setBaseAndExtent(a, 1, a, 4))
  await edit.click()
  await focus(second, 0, 2 * line.length + 2)
  await read.click()
  await article(second).locator('p').last().evaluate(p => getSelection().setBaseAndExtent(p, 0, p, 1))
  await edit.click()
  await focus(second, 2 * line.length + 3)
  await page.keyboard.insertText('末段')
  await area.press('Control+s')
  await page.locator('.save-state.clean').waitFor()
  const saved = await disk()
  assert.equal(saved.chapters[1].text, raw + '末段')
  await open()
  await focus(second, 2 * line.length + 5)
  assert.equal(await area.inputValue(), line + '\n\n' + line + '\n末段')
  console.log('PASS paragraph endpoints, trailing empty line, preserved mixed endings and exact reopen')

  await read.click()
  await jump.selectOption(third)
  await article(third).locator('p').first().evaluate(p => getSelection().setBaseAndExtent(p.firstChild, 0, p.firstChild, 2))
  const draft = '尚未恢复的草稿。'
  await call('stage_checkpoint', {request:{projectId, documentId, chapterId:third,
    text:draft, expectedRevision:saved.revision, commandId:randomUUID()}})
  const staged = await call('refresh_project')
  assert.deepEqual(staged.drafts.map(d => [d.chapterId, d.text]), [[third, draft]])
  await edit.click()
  await page.getByText(/阅读内容已变化/).first().waitFor()
  assert.ok(await view.isVisible())
  assert.equal(await area.getAttribute('data-document'), second)
  assert.equal(await page.evaluate(() => getSelection().toString()), '草稿')
  assert.deepEqual((await call('refresh_project')).drafts, staged.drafts)
  assert.deepEqual(await disk(), saved)
  await open()
  const recovery = page.getByTestId('recovery-dialog')
  await recovery.getByTestId('recovery-use').click()
  await recovery.getByTestId('recovery-confirm').click()
  await recovery.waitFor({state:'detached'})
  await open()
  assert.equal(await area.getAttribute('data-document'), third)
  assert.equal(await area.inputValue(), draft)
  assert.equal((await disk()).revision, saved.revision + 1)
  assert.deepEqual((await call('refresh_project')).drafts, [])
  console.log('PASS newly staged draft blocks navigation and survives until explicit recovery and reopen')
}, {timeoutMs:12000, afterReply:cmd => cmd === 'refresh_project' && pending?.promise})
