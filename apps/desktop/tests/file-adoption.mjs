// P0-06-APPLY-CHANGE-TRIAL. Accept only the highlighted passage. Verify raw
// chapters after explicit saves, including changes invisible in a textarea.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const first = '雾灯闪了三下。\r\n潮声未歇，船已离港。'
const second = '远处的书箱。\r\n𠮷野读到了 e\u0301 的回音。\r钟楼里的灯熄灭了。\n'
const revised = second.replace('e\u0301', 'o\u0308')

await runStudio(async context => {
  const { page } = context
  const { a, b, initial, read, reopen, button, area, dialog, prompt, adopt, confirm, resume,
    compare, pick, marks, selection, count, isolated } = await adoptionFixture(context, first, second)
  let revision = initial.revision
  const undo = button('撤销采纳')
  const redo = button('重做采纳')
  const saved = async text => {
    await area.press('Control+s')
    await page.locator('.save-state.clean').waitFor()
    const work = await read()
    assert.equal(work.revision, ++revision)
    assert.deepEqual(work.chapters.map(c => [c.id, c.text]), [[a, first], [b, text]])
  }
  const accept = async (raw, offset, selected) => {
    await adopt.click()
    await confirm.click()
    await selection(b, raw, offset, selected)
    await undo.waitFor()
    await saved(raw)
  }

  assert.equal(await area.getAttribute('data-document'), a)
  await compare()
  await pick(first.replace('三', '四') + revised)
  await marks('三', '四')
  await page.keyboard.press('F7')
  await marks('e\u0301', 'o\u0308')
  assert.equal(await adopt.count(), 1, 'a single complete grapheme must be available for review')
  await adopt.click()
  const cancel = button('取消', prompt)
  await cancel.waitFor()
  assert.ok(await cancel.evaluate(el => el === document.activeElement))
  const preview = await prompt.textContent()
  assert.ok(preview.includes('e\u0301') && preview.includes('o\u0308'))
  await page.keyboard.press('Shift+F7')
  await page.keyboard.press('Escape')
  await prompt.waitFor({ state: 'hidden' })
  await marks('e\u0301', 'o\u0308')
  await adopt.click()
  await cancel.click()
  await prompt.waitFor({ state: 'hidden' })
  assert.equal(await area.inputValue(), lf(first))
  assert.equal(count('save_document'), 0)
  assert.deepEqual(await read(), initial)
  console.log('PASS preview shows both complete graphemes, Escape and Cancel preserve the selected difference')

  await accept(revised, lf(revised).indexOf('o\u0308'), 'o\u0308')
  await area.press('Control+z')
  await redo.waitFor()
  await saved(second)
  await area.press('Control+y')
  await undo.waitFor()
  await saved(revised)
  await compare(true)
  await pick(first.replace('三', '四') + revised)
  await marks('三', '四')
  assert.ok(await button('下一处', dialog).isDisabled())
  console.log('PASS second namesake adopted, saved, undone and redone with its original raw line endings')

  // The DOM spelling stays LF for both CR and CRLF. Read back Rust data
  // at each transition so a visually identical but lost edit cannot pass.
  const normalized = revised.replace('\r钟', '\r\n钟')
  await button('当前章节', dialog).click()
  await pick(normalized)
  await marks('\r', '\r\n')
  await accept(normalized, lf(normalized).indexOf('\n钟'), '\n')
  await undo.click()
  await redo.waitFor()
  await saved(revised)
  await redo.click()
  await undo.waitFor()
  await saved(normalized)
  console.log('PASS standalone CR to CRLF and button undo/redo verified against saved raw text')

  const inserted = normalized.replace('灯', '灯影')
  const position = lf(inserted).indexOf('影')
  await compare(true)
  await pick(inserted)
  await marks('', '影')
  await accept(inserted, position, '影')
  await compare(true)
  await pick(normalized)
  await marks('影', '')
  await accept(normalized, position, '')
  await page.keyboard.insertText('下')
  await undo.waitFor({ state: 'hidden' })
  await redo.waitFor({ state: 'hidden' })
  const final = normalized.replace('灯', '灯下')
  await compare(true)
  await pick(final, 'match')
  assert.equal(await adopt.count(), 0)
  await button('关闭', dialog).click()
  await dialog.waitFor({ state: 'hidden' })
  await isolated(6)
  await page.evaluate(() => window.synthetic.close())
  await page.waitForFunction(() => window.synthetic.closed)
  await reopen()
  const work = await read()
  assert.equal(work.revision, revision + 1)
  assert.deepEqual(work.chapters.map(c => c.text), [first, final])
  assert.equal(await area.inputValue(), lf(final))
  for (const action of [resume, undo, redo]) assert.ok(!await action.isVisible())
  await isolated(6)
  console.log('PASS insert, delete, type at deletion caret, reselect current scope, close and reopen without file writes')
}, { timeoutMs: 15000 })
