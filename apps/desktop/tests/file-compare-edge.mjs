// P0-06-FILE-COMPARE-TRIAL. Exercise the real comparison worker and native
// saved manuscript. Inject reply faults only after the worker has run.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

const first = '浪花卷走了船票。\r\n雨停了。'
const second = '𠮷野打开屏幕。\r\n最后一条消息是👩🏽‍💻'
const reverse = second + first
const changed = reverse.replace('👩🏽‍💻浪花', '帆影')
let fault = false

await runStudio(async ({ page, request, commands, open }) => {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const call = async (cmd, args = {}) => {
    const reply = await request(cmd, { projectId, ...args })
    assert.equal(reply.error, undefined, cmd + ' ' + reply.error)
    return reply.value
  }
  const read = async () => (await call('refresh_project')).works[0]
  const seed = await read()
  const { documentId } = seed
  const a = seed.chapters[0].id
  const add = (chapterId, expectedRevision) => call('edit_chapters', { documentId, chapterId, expectedRevision,
    commandId: randomUUID(), action: { kind: 'create', title: '回程' } })
  const b = await add(a, seed.revision)
  const c = await add(b.selectedId, b.work.revision)
  let expectedRevision = c.work.revision
  for (const [chapterId, text] of [[a, first], [b.selectedId, second]]) {
    expectedRevision = await call('save_document', { request: {
      projectId, documentId, chapterId, text, expectedRevision, commandId: randomUUID(),
    } })
  }
  const initial = await read()
  assert.deepEqual(initial.chapters.map(ch => ch.text), [first, second, ''])
  await open()
  const area = page.locator('[data-kind=script] textarea.prose')
  const dialog = page.getByRole('dialog', { name: '对照外部稿', exact: true })
  const button = (name, scope = dialog) => scope.getByRole('button', { name, exact: true })
  const resume = button('继续对照', page)
  const result = dialog.getByTestId('file-comparison')
  const here = dialog.getByTestId('file-current-mark')
  const there = dialog.getByTestId('file-other-mark')
  const match = () => result.and(page.locator('[data-state=match]')).waitFor()
  const openCompare = async () => {
    await button('文件', page).click()
    await page.getByRole('menuitem', { name: '对照外部稿', exact: true }).click()
    await button('选择对照稿').waitFor()
  }
  const jump = async (id, start, selected) => {
    await button('回正文修改').click()
    await dialog.waitFor({ state: 'hidden' })
    await page.waitForFunction(id => {
      const field = document.activeElement
      return field.matches('textarea.prose') && field.dataset.document === id && !field.readOnly
    }, id)
    assert.deepEqual(await area.evaluate(el => [el.selectionStart, el.selectionEnd,
      el.value.slice(el.selectionStart, el.selectionEnd)]), [start, start + selected.length, selected])
    await resume.waitFor()
  }
  let reference, picks = 0
  await page.exposeFunction('readText', async args => {
    assert.deepEqual(args, { projectId })
    picks++
    return call('choose_manuscript_source', { testManuscriptUtf8: reference })
  })
  await page.evaluate(() => {
    const run = window.testCommand
    window.testCommand = async (cmd, args) => cmd === 'choose_manuscript_source'
      ? { value: await window.readText(args) } : run(cmd, args)
    window.Worker = class extends Worker {
      constructor(url, options) {
        super(url, options)
        const mode = window.workerFault
        if (!mode || !String(url).includes('fileCompare.worker')) return
        window.workerFault = undefined
        this.addEventListener('message', event => {
          event.stopImmediatePropagation()
          if (mode === 'error') this.dispatchEvent(new ErrorEvent('error', { cancelable: true }))
          if (mode === 'messageerror') this.dispatchEvent(new MessageEvent('messageerror'))
          if (mode === 'false-match')
            this.dispatchEvent(new MessageEvent('message', { data: { ranges: [], truncated: false } }))
          if (mode === 'delay') {
            const deliver = this.onmessage
            window.deliverLate = async () => {
              const stopped = this.stopped
              await deliver.call(this, event)
              return stopped
            }
          }
        }, { once: true })
      }
      terminate() { this.stopped = true; super.terminate() }
    }
  })
  const pick = async (text, mode) => {
    reference = text
    if (mode) await page.evaluate(mode => { window.workerFault = mode }, mode)
    const label = await result.count() ? '重新选择' : '选择对照稿'
    await button(label).click()
  }
  const order = async () => {
    const list = dialog.getByRole('region', { name: '对照顺序' })
    assert.deepEqual(await list.getByRole('checkbox').evaluateAll(rows => rows.map(el => el.dataset.chapterId)),
      [b.selectedId, a, c.selectedId])
  }
  await openCompare()
  await button('自选章节').click()
  await button('上移第 2 章 · 回程').click()
  await button('仅看对照顺序').click()
  await order()
  for (const [mode, message] of [['error', '暂时无法计算'], ['false-match', '未能核实'], ['messageerror', '暂时无法计算']]) {
    await pick(changed, mode)
    await dialog.getByRole('alert').filter({ hasText: message }).waitFor()
    assert.equal(await result.count(), 0)
  }
  await pick(reverse, 'delay')
  await page.waitForFunction(() => !!window.deliverLate)
  await button('取消对照').click()
  await dialog.getByRole('status').filter({ hasText: '已取消对照' }).waitFor()
  assert.equal(await result.count(), 0)
  await pick(changed)
  await here.waitFor()
  const before = commands.length
  assert.ok(await page.evaluate(() => window.deliverLate()), 'Cancellation must terminate the previous worker')
  assert.ok(!commands.slice(before).includes('refresh_project'))
  assert.equal(await here.textContent(), '👩🏽‍💻浪花')
  assert.equal(await there.textContent(), '帆影')
  assert.match(await result.innerText(), /差异跨章/u)
  console.log('PASS worker error, invalid equality and cancelled late reply cannot overwrite a new comparison')

  // Cross-chapter edits never select the adjacent chapter. EOF belongs to
  // the last chosen chapter even when that chapter contains no characters.
  await jump(b.selectedId, second.replace('\r\n', '\n').indexOf('👩🏽‍💻'), '👩🏽‍💻')
  await resume.click()
  await order()
  await pick(reverse + '后记')
  await there.waitFor()
  assert.equal(await here.textContent(), '')
  assert.equal(await there.textContent(), '后记')
  await jump(c.selectedId, 0, '')
  await resume.click()
  await button('当前章节').click()
  await pick('')
  await match()
  await pick(' \t　')
  await there.waitFor()
  assert.equal(await there.textContent(), ' \t　')
  assert.deepEqual(await there.locator('[data-symbol]').evaluateAll(rows => rows.map(el => el.dataset.symbol)),
    ['·', 'Tab', '全角空格'])
  await jump(c.selectedId, 0, '')
  assert.deepEqual(await read(), initial)
  assert.ok(!commands.includes('save_document'))
  console.log('PASS custom reverse order, cross-chapter glyph, empty last chapter, blank reference and visible spaces')

  // The fixture rejects a real SQLite save. Never select another reference
  // or discard the unsaved input on the failed continuation.
  const attempts = picks
  await call('test_save_fault', { enabled: true })
  fault = true
  const input = '尚未寄出的信。'
  await page.keyboard.insertText(input)
  await resume.click()
  await page.locator('.save-state.error').waitFor()
  assert.equal(await dialog.count(), 0)
  assert.equal(await area.inputValue(), input)
  assert.equal(picks, attempts)
  assert.deepEqual(await read(), initial)
  await call('test_save_fault', { enabled: false })
  fault = false
  await resume.click()
  await button('选择对照稿').waitFor()
  assert.equal(picks, attempts)
  await pick(input)
  await match()
  await button('关闭').click()
  await dialog.waitFor({ state: 'hidden' })
  assert.equal(await resume.count(), 0)
  const saved = await read()
  assert.equal(saved.revision, initial.revision + 1)
  assert.deepEqual(saved.chapters.map(ch => ch.text), [first, second, input])
  assert.deepEqual(commands.filter(cmd => /export|^import_manuscript$|^edit_chapters$/u.test(cmd)), [])
  console.log('PASS failed save prevents selection, explicit retry commits once and Close clears the shortcut')

  // The grouped range may include matching lines. Even with code points
  // visible at minimum size, the action must be reachable and caret-only.
  const draft = Array.from({ length: 104 }, (_, i) => '渡口 ' + (i + 1) + '，潮水退了。请确认旧稿。\n').join('')
  await area.fill(draft)
  await openCompare()
  await button('当前章节').click()
  await pick(draft.replaceAll('退', '涨'))
  await dialog.getByText(/第 100 处合并/u).waitFor()
  for (let i = 1; i < 100; i++) await page.keyboard.press('F7')
  await dialog.getByText(/合并段内/u).waitFor()
  await button('字符编码').click()
  await page.setViewportSize({ width: 750, height: 510 })
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
  const action = await button('回正文修改').boundingBox()
  const notice = await dialog.getByRole('status').boundingBox()
  assert.ok(action && notice && action.y + action.height <= notice.y)
  for (const mark of [here, there]) {
    assert.ok(await mark.evaluate(el => {
      const line = el.getClientRects()[0], view = el.parentElement.getBoundingClientRect()
      return line.top >= view.top - 2 && line.bottom <= view.bottom + 2
    }))
  }
  await jump(c.selectedId, draft.indexOf('退', draft.indexOf('渡口 100，')), '')
  assert.equal(await area.inputValue(), draft)
  assert.equal((await read()).revision, saved.revision + 1)
  console.log('PASS compact 104-change view, visible highlights and action, grouped differences return to a caret')
}, { timeoutMs: 15000, expectedError: (cmd, error) => fault && cmd === 'save_document' && error === 'MIGRATION_SQL_FAILED' })
