import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'

let rejected = false
await runStudio(async ({ page, commands, open, request }) => {
  const area = page.getByRole('textbox', { name: '正文', exact: true })
  const jump = page.getByRole('dialog', { name: '转到行列' })
  const input = jump.getByRole('textbox', { name: '行号或行列' })
  const go = jump.getByRole('button', { name: '转到此处' })
  const button = name => page.getByRole('button', { name, exact: true })
  const position = field => field.evaluate(a => [a.selectionStart, a.selectionEnd, a.scrollTop, document.activeElement === a])
  const submit = async value => {
    await input.fill(value)
    await input.press('Enter')
    await jump.waitFor({ state: 'detached' })
  }
  const before = '小船。\n'.repeat(85)
  const source = before + '𠮷🌙停泊。\n\n第二天。\n'
  await area.fill(source)
  await area.press('Control+s')
  await page.locator('.save-state.clean').waitFor()
  await area.evaluate(a => { a.focus(); a.setSelectionRange(8, 13, 'backward'); a.scrollTop = 0 })
  const original = await position(area)
  const saves = () => commands.filter(c => c === 'save_document').length
  const saved = saves()
  await area.press('Control+g')
  assert.equal(await input.inputValue(), '3:1')
  await input.dispatchEvent('compositionstart')
  await input.press('Enter')
  await input.press('Escape')
  assert.equal(await jump.isVisible(), true, 'candidate keys must stay in the composing input')
  await input.dispatchEvent('compositionend')
  await input.fill('90')
  await jump.getByText('本章只有 89 行。', { exact: true }).waitFor()
  assert.equal(await go.isDisabled(), true)
  await input.fill('87:2')
  assert.equal(await go.isDisabled(), true)
  await input.press('Escape')
  await jump.waitFor({ state: 'detached' })
  assert.deepEqual(await position(area), original)
  assert.equal(await area.evaluate(a => a.selectionDirection), 'backward')
  await button('章节').click()
  await page.getByRole('menuitem', { name: '转到行列' }).click()
  await input.fill('８６：３')
  await jump.getByText('第 86 行 · 第 3 列', { exact: true }).waitFor()
  await go.click()
  const at = before.length + '𠮷🌙'.length
  const moved = await position(area)
  assert.deepEqual([moved[0], moved[1], moved[3]], [at, at, true])
  assert.ok(moved[2] > 0)
  assert.equal(await area.inputValue(), source)
  assert.equal(saves(), saved)
  await page.locator('.writing-foot .jump-position').click()
  await submit('89')
  assert.deepEqual((await position(area)).slice(0, 2), [source.length, source.length])
  await page.keyboard.insertText('潮。')
  await area.press('Control+g')
  await submit('1')
  await area.press('Control+z')
  assert.equal(await area.inputValue(), source, 'jumping must preserve the editor undo stack')
  console.log('Passed cancellation, blank and trailing lines, supplementary characters and undo')

  // IME ownership must suppress the shortcut. It must also remain reachable
  // from command search with the writing status bar hidden.
  await area.dispatchEvent('compositionstart')
  await area.press('Control+g')
  assert.equal(await jump.count(), 0)
  await area.dispatchEvent('compositionend')
  await page.getByRole('checkbox', { name: '显示正文状态栏' }).uncheck()
  await page.keyboard.press('F3')
  await page.getByLabel('查找命令', { exact: true }).fill('转到行列')
  await page.getByRole('option', { name: /转到行列/u }).click()
  await submit('87:1')
  const blank = before.length + '𠮷🌙停泊。\n'.length
  assert.deepEqual((await position(area)).slice(0, 2), [blank, blank])
  await page.getByRole('checkbox', { name: '显示正文状态栏' }).check()
  await page.setViewportSize({ width: 1580, height: 920 })
  await page.locator('[data-kind=script] .desk-label').click()
  await page.getByRole('menuitem', { name: '左右拆分', exact: true }).click()
  await button('联动编辑当前章节').click()
  const linked = page.getByRole('textbox', { name: '联动正文', exact: true })
  await page.locator('.linked-paper .jump-position').click()
  await submit('2:2')
  assert.deepEqual(await position(linked), [5, 5, 0, true])
  assert.deepEqual((await position(area)).slice(0, 2), [blank, blank])
  await page.keyboard.insertText('插入')
  await page.evaluate(() => window.synthetic.close())
  await page.waitForFunction(() => window.synthetic.closed)
  await page.setViewportSize({ width: 750, height: 510 })
  await open()
  await page.waitForFunction(() => document.activeElement?.classList.contains('prose'))
  assert.equal(await area.inputValue(), source.slice(0, 5) + '插入' + source.slice(5))
  assert.deepEqual((await position(area)).slice(0, 2), [7, 7])
  await area.press('Control+g')
  await input.fill('86:3')
  const box = await jump.boundingBox()
  assert.ok(box && box.x >= 0 && box.y >= 0 && box.x + box.width <= 750 && box.y + box.height <= 510)
  await go.click()
  assert.deepEqual((await position(area)).slice(0, 2), [at + 2, at + 2])
  console.log('Passed composition guard, command search, linked panes, SQLite reopen and minimum window')

  const [{ id: projectId }] = (await request('list_projects', {})).value
  const fault = async enabled => {
    const reply = await request('test_save_fault', { projectId, enabled })
    assert.equal(reply.error, undefined)
    rejected = enabled
  }
  await fault(true)
  await page.keyboard.insertText('岸')
  const draft = await area.inputValue()
  await area.press('Control+g')
  await input.fill('2:2')
  await page.evaluate(() => window.synthetic.close())
  await page.getByRole('dialog', { name: '正文还没有保存' }).waitFor()
  assert.equal(await page.evaluate(() => window.synthetic.closed), false)
  await fault(false)
  await button('继续编辑').click()
  await input.and(page.locator(':focus')).waitFor()
  assert.equal(await input.inputValue(), '2:2')
  await page.keyboard.press('Enter')
  await jump.waitFor({ state: 'detached' })
  assert.deepEqual((await position(area)).slice(0, 2), [5, 5])
  assert.equal(await area.inputValue(), draft)
  await page.evaluate(() => window.synthetic.close())
  await page.waitForFunction(() => window.synthetic.closed)
  await open()
  await page.waitForFunction(() => document.activeElement?.classList.contains('prose'))
  assert.equal(await area.inputValue(), draft)
  assert.deepEqual((await position(area)).slice(0, 2), [5, 5])
  console.log('Passed blocked close, retained jump query, resume focus and save retry')

  // Chromium accepts a selection inside an emoji but edits at the next
  // grapheme boundary. A visually impossible column must keep the form open.
  const combined = '首\n甲👩‍💻乙！\n尾'
  await area.fill(combined)
  await area.press('Control+g')
  await input.fill('2:3')
  await input.press('Enter')
  assert.ok(await jump.isVisible())
  assert.ok(await go.isDisabled())
  await jump.getByText(/第 2 列或第 5 列/u).waitFor()
  await page.keyboard.press('Delete')
  assert.equal(await area.inputValue(), combined)
  await submit('2:5')
  await page.keyboard.insertText('到')
  const inserted = combined.replace('乙', '到乙')
  assert.equal(await area.inputValue(), inserted)
  await page.evaluate(() => window.synthetic.close())
  await page.waitForFunction(() => window.synthetic.closed)
  // A mark saved by an older version must not put the user back inside 👩‍💻.
  await page.evaluate(key => {
    const record = JSON.parse(localStorage.getItem(key))
    record.caret = '首\n甲👩'.length
    localStorage.setItem(key, JSON.stringify(record))
  }, 'vss.writer.caret.v1.' + projectId)
  await open()
  await page.waitForFunction(() => document.activeElement?.classList.contains('prose'))
  assert.equal(await area.inputValue(), inserted)
  assert.deepEqual((await position(area)).slice(0, 2), [0, 0])
  console.log('Passed grapheme guard, exact native insertion and rejection of an unsafe older mark')

  await page.setViewportSize({ width: 1216, height: 764 })
  const wrapped = ('海风𠮷🌙远处亮了。'.repeat(15) + '\n').repeat(110)
  await area.fill(wrapped)
  const font = page.getByLabel('正文字号', { exact: true })
  await font.selectOption('14')
  await area.press('Control+g')
  await submit('40:45')
  const offset = (await position(area))[0]
  const visible = async () => {
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
    assert.deepEqual((await position(area)).slice(0, 2), [offset, offset])
    return area.evaluate(a => {
      const mirror = a.parentElement.querySelector('.mirror').cloneNode(false)
      mirror.style.width = a.clientWidth + 'px'
      mirror.textContent = a.value
      a.after(mirror)
      const range = document.createRange()
      range.setStart(mirror.firstChild, a.selectionStart)
      range.setEnd(mirror.firstChild, a.selectionStart + 1)
      const box = range.getBoundingClientRect()
      const top = box.top - mirror.getBoundingClientRect().top - a.scrollTop
      mirror.remove()
      return top >= -1 && top + box.height <= a.clientHeight + 1
    })
  }
  assert.ok(await visible())
  for (const size of ['30', '16', '28']) {
    await font.selectOption(size)
    assert.ok(await visible(), 'keep the visible insertion point on screen at ' + size + 'px')
  }
  await page.evaluate(() => window.synthetic.close())
  await page.waitForFunction(() => window.synthetic.closed)
  await open()
  await page.waitForFunction(() => document.activeElement?.classList.contains('prose'))
  assert.equal(await area.inputValue(), wrapped)
  assert.ok(await visible())
  // Force a font change before the native scroll event, in the same DOM
  // turn. A cached caret must not override an intentional scroll to the top.
  await font.evaluate(select => {
    const area = document.querySelector('textarea.prose')
    area.scrollTop = 0
    select.value = '18'
    select.dispatchEvent(new Event('change', { bubbles:true }))
  })
  assert.equal(await font.inputValue(), '18')
  assert.equal(await visible(), false, 'do not pull the reader away from a deliberate scroll')
  assert.equal((await position(area))[2], 0)
  console.log('Passed repeated live font changes, reopening and preserving an intentional scroll')

  // A short suffix can still wrap over many screens. Never skip the full
  // measurement unless the hard-line suffix fits below the target anchor.
  const prefix = ('　“起雾了。”她说。'.repeat(20) + '\n').repeat(100)
  const longLine = '她回头，望向旧码头。“是那艘船吗？”'.repeat(120)
  const end = '𠮷🌙港口。\n'
  await area.fill(prefix + longLine + '\n' + end)
  const bottomGap = () => area.evaluate(a => a.scrollHeight - a.clientHeight - a.scrollTop)
  await area.press('Control+g')
  await submit('101:1')
  assert.equal((await position(area))[0], prefix.length)
  assert.ok(await bottomGap() > 500, 'a wrapped suffix must not force the bottom')
  await area.press('Control+g')
  await submit('102:3')
  assert.equal((await position(area))[0], prefix.length + longLine.length + 1 + '𠮷🌙'.length)
  assert.ok(Math.abs(await bottomGap()) <= 1)
  await area.press('Control+g')
  await submit('1')
  assert.deepEqual((await position(area)).slice(0, 3), [0, 0, 0])
  assert.equal(await area.inputValue(), prefix + longLine + '\n' + end)
  assert.equal(await page.locator('.manuscript .mirror').count(), 1)
  console.log('Passed long wrapped line, final short paragraph and return to start')
}, { expectedError: (command, error) => rejected && command === 'save_document' && error === 'MIGRATION_SQL_FAILED' })
