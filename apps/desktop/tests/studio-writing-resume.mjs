// Only window signals and the close_project acknowledgement are simulated.
// Every open_recent reopens and verifies the synthetic SQLite file.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

let failing = false
await runStudio(async ({ page, request, open, commands }) => {
  const area = page.getByRole('textbox', { name: '正文', exact: true })
  const button = name => page.getByRole('button', { name, exact: true })
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const chapterId = await area.getAttribute('data-document')
  const documentId = await page.getByLabel('当前作品', { exact: true }).inputValue()
  const call = async (command, args = {}) => {
    const reply = await request(command, { projectId, ...args })
    assert.equal(reply.error, undefined, command + ' ' + reply.error)
    return reply.value
  }
  const key = 'vss.writer.caret.v1.' + projectId
  const record = () => page.evaluate(key => localStorage.getItem(key), key)
  const ready = async () => {
    await page.waitForFunction(() => {
      const area = document.querySelector('textarea.prose')
      return area && !area.readOnly && document.activeElement === area
    })
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done()))))
  }
  const select = (start, end, top, direction = 'backward') => area.evaluate((area, point) => {
    area.focus()
    area.setSelectionRange(point.start, point.end, point.direction)
    area.scrollTop = point.top
  }, { start, end, top, direction })
  const point = () => area.evaluate(area => ({
    start: area.selectionStart, end: area.selectionEnd, top: area.scrollTop,
    height: area.clientHeight, line: parseFloat(getComputedStyle(area).lineHeight),
  }))
  const quit = async () => {
    await page.evaluate(() => window.synthetic.close())
    await page.waitForFunction(() => window.synthetic.closed)
  }
  const library = async () => {
    await button('项目库').click()
    await page.locator('button.recent').filter({ hasText: '合成事件项目' }).click()
    await ready()
  }
  const check = async (text, caret) => {
    await ready()
    assert.equal(await area.inputValue(), text)
    assert.equal(await area.getAttribute('data-document'), chapterId)
    const pos = await point()
    assert.deepEqual([pos.start, pos.end], [caret, caret], 'reopening must never leave a selection to overwrite')
    return pos
  }
  const target = '灯又亮了。𠮷🌙'
  const prefix = '潮水卷回了旧信。\n'.repeat(120)
  const text = prefix + target + '\n她听见了回声。\n'.repeat(44)
  await area.fill(text)
  const line = (await point()).line
  await select(prefix.length, prefix.length + target.length, line * 109 + 4)
  const before = await point()
  await quit()
  await open()
  const first = await check(text, prefix.length)
  assert.equal(first.top, before.top)
  assert.doesNotMatch(await record(), /潮水|旧信|灯又亮了|𠮷|远山|合成事件项目|Synthetic/u)

  // Type immediately after reopening. A previous backward selection must
  // collapse to its active edge, even when the replacement would be reversible.
  const addition = '再等一会儿。'
  await page.keyboard.insertText(addition)
  await quit()
  await page.setViewportSize({ width: 750, height: 510 })
  await open()
  const edited = prefix + addition + text.slice(prefix.length)
  const second = await check(edited, prefix.length + addition.length)
  assert.ok(second.top > 0)
  const visible = await area.evaluate(area => {
    const mirror = area.parentElement.querySelector('.mirror')
    mirror.style.width = area.clientWidth + 'px'
    mirror.textContent = area.value
    const range = document.createRange()
    range.setStart(mirror.firstChild, area.selectionStart)
    range.setEnd(mirror.firstChild, area.selectionStart + 1)
    const box = range.getBoundingClientRect()
    const top = box.top - mirror.getBoundingClientRect().top - area.scrollTop
    mirror.replaceChildren()
    return top >= 0 && top + box.height <= area.clientHeight
  })
  assert.ok(visible, 'the previously visible caret must still be on screen at the minimum window size')
  const saved = commands.filter(c => c === 'save_document').length
  await select(prefix.length, prefix.length + addition.length + target.length, second.top, 'forward')
  await library()
  await check(edited, prefix.length + addition.length + target.length)
  assert.equal(commands.filter(c => c === 'save_document').length, saved)
  assert.ok(commands.includes('close_project'))
  console.log('Passed backward/forward selections, immediate typing and close, smaller window and library return')

  // A changed document revision wins even if every displayed offset fits.
  const { works } = await call('refresh_project')
  const work = works.find(w => w.documentId === documentId)
  const changed = edited.replace('潮水', '清晨')
  await call('save_document', { request: { projectId, documentId, chapterId,
    text: changed, expectedRevision: work.revision, commandId: randomUUID() } })
  await page.setViewportSize({ width: 1450, height: 870 })
  await open()
  assert.equal((await check(changed, 0)).top, 0)

  const enabled = page.getByRole('checkbox', { name: '重开项目时回到停笔处', exact: true })
  await enabled.uncheck()
  await select(9, 9, 0)
  await quit()
  await open()
  await check(changed, 0)
  assert.equal(await enabled.isChecked(), false)
  assert.doesNotMatch(await record(), /caret|documentId|chapterId/u)
  await enabled.check()

  // A deliberately offscreen caret stays offscreen. Closing from overview
  // must use the last visible viewport, not the hidden, zero-width textarea.
  await select(9, 9, line * 63)
  const scrolled = await point()
  await button('总览').click()
  await area.waitFor({ state: 'hidden' })
  await quit()
  await open()
  assert.equal((await check(changed, 9)).top, scrolled.top)
  await select(200, 211, 570)
  await button('阅读作品').click()
  await page.getByRole('region', { name: '主阅读区正文', exact: true }).waitFor()
  await quit()
  await open()
  assert.equal((await check(changed, 200)).top, 570)
  console.log('Passed same-length revision change, opt-out, separate scroll and closing from overview and reading')

  // Close after a real SQLite save fault, then explicitly discard. The old
  // position still belongs to the old disk draft, never to failed input.
  await select(40, 40, 0)
  await area.press('Control+s')
  await page.getByText('正文已保存到项目目录。', { exact: true }).waitFor()
  const safe = await record()
  await call('test_save_fault', { enabled: true })
  failing = true
  await area.fill('只在窗口里的未确认草稿。')
  await page.evaluate(() => window.synthetic.close())
  await button('放弃修改…').waitFor()
  assert.equal(await record(), safe)
  await call('test_save_fault', { enabled: false })
  failing = false
  await button('放弃修改…').click()
  await button('确认放弃并关闭').click()
  await page.waitForFunction(() => window.synthetic.closed)
  assert.equal(await record(), safe)
  await open()
  await check(changed, 40)

  // Closing a second, explicitly linked pane must resume that pane's
  // active edge. The primary pane still owns its separate in-session caret.
  await page.locator('[data-kind=script] .desk-label').click()
  await page.getByRole('menuitem', { name: '左右拆分', exact: true }).click()
  await button('联动编辑当前章节').click()
  const linked = page.getByRole('textbox', { name: '联动正文', exact: true })
  await linked.evaluate(el => { el.focus(); el.setSelectionRange(13, 17, 'forward'); el.scrollTop = 0 })
  assert.equal((await point()).start, 40)
  await quit()
  await open()
  await check(changed, 17)
  console.log('Passed manual save, save fault, explicit discard and active linked pane')

  // Preference writes can be denied. Even a malformed mark combined with
  // a quota error must leave the writer usable and allow a verified close.
  await page.evaluate(key => localStorage.setItem(key, '{'), key)
  await page.addInitScript(key => {
    const save = Storage.prototype.setItem
    Storage.prototype.setItem = function (name, value) {
      if (name === key) throw new DOMException('Synthetic quota', 'QuotaExceededError')
      save.call(this, name, value)
    }
  }, key)
  await open()
  await check(changed, 0)
  await page.keyboard.insertText('序。')
  await quit()
  await open()
  await check('序。' + changed, 0)
  console.log('Passed corrupt preference, storage failure and byte-exact reopen')
}, { expectedError: (command, error) => failing && command === 'save_document' && error === 'MIGRATION_SQL_FAILED' })

// Recreate the pre-upgrade display, not a guessed pixel delta. A mark near
// the end of a punctuation-heavy paragraph may otherwise reopen many pages
// above the insertion point even at the same window size and font.
await runStudio(async ({ page, open, request }) => {
  const area = page.getByRole('textbox', { name: '正文', exact: true })
  const [{ id }] = (await request('list_projects', {})).value
  const key = 'vss.writer.caret.v1.' + id
  const prefix = '“渡轮还没来？”“快了。”她轻声说，“看见灯了吗？”'.repeat(900) + '\n'
  const text = prefix + '𠮷🌙码头见。'
  const quit = async () => {
    await page.evaluate(() => window.synthetic.close())
    await page.waitForFunction(() => window.synthetic.closed)
  }
  await area.fill(text)
  await area.press('Control+s')
  await page.locator('.save-state.clean').waitFor()
  await page.addStyleTag({ content: '.manuscript .prose { text-spacing-trim:initial !important }' })
  const legacyHeight = await area.evaluate((a, offset) => {
    a.focus()
    a.setSelectionRange(offset, offset)
    a.scrollTop = a.scrollHeight
    return a.scrollHeight
  }, prefix.length)
  await quit()
  const saved = await page.evaluate(k => JSON.parse(localStorage.getItem(k)), key)
  assert.equal(saved.caret, prefix.length)
  assert.equal(saved.fullPunctuation, undefined)
  await open()
  await area.and(page.locator(':focus')).waitFor()
  const now = await area.evaluate(a => {
    const ruler = a.parentElement.querySelector('.mirror').cloneNode(false)
    ruler.style.width = a.clientWidth + 'px'
    ruler.textContent = a.value
    a.after(ruler)
    const range = document.createRange()
    range.setStart(ruler.firstChild, a.selectionStart)
    range.setEnd(ruler.firstChild, a.selectionStart + 2)
    const box = range.getBoundingClientRect()
    const top = box.top - ruler.getBoundingClientRect().top - a.scrollTop
    ruler.remove()
    return {
      start: a.selectionStart, end: a.selectionEnd, height: a.scrollHeight,
      visible: top >= -1 && top + box.height <= a.clientHeight + 1,
      full: getComputedStyle(a).getPropertyValue('text-spacing-trim') === 'space-all',
    }
  })
  assert.deepEqual([now.start, now.end], [prefix.length, prefix.length])
  assert.ok(now.visible, 'last-line caret from the old layout must remain visible')
  assert.equal(await area.inputValue(), text)
  await quit()
  assert.equal(await page.evaluate(k => !!JSON.parse(localStorage.getItem(k)).fullPunctuation, key), now.full)
  // Conversely, an author reading near the end with the caret at the start
  // must still be reading near the end after the one-time layout change.
  await page.evaluate(({ key, saved }) => {
    localStorage.setItem(key, JSON.stringify({ ...saved, caret: 0 }))
  }, { key, saved })
  await open()
  await area.and(page.locator(':focus')).waitFor()
  assert.ok(await area.evaluate(a =>
    a.selectionStart === 0 && a.scrollTop > 0 && a.scrollHeight - a.clientHeight - a.scrollTop < a.clientHeight
  ), 'preserve a deliberate scroll away from the caret')
  console.log('Passed legacy punctuation mark and unchanged last-line caret', legacyHeight, now.height)
})
