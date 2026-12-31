// P0-06-REWRITE-TRIAL. Drive the real writer through validation,
// failed commit, retry and a conflicting save in the sibling chapter.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const first = '雾灯闪了三下。\r\n夜航船离港。'
const second = '钟楼里的灯熄灭了。\n'
const changed = first.replace('三', '五')
const reference = first.replace('三', '四') + second
let failing = false

await runStudio(async context => {
  const { page } = context
  const { a, b, initial, read, write, call, button, area, dialog, adopt, confirm, resume,
    compare, pick, marks, selection, count, isolated } = await adoptionFixture(context, first, second)
  const rewrite = button('自行改写', dialog)
  const edit = page.getByRole('dialog', { name: '自行改写此处', exact: true })
  const field = edit.getByRole('textbox', { name: '改写内容' })
  const next = button('预览改写', edit)
  const review = page.getByRole('dialog', { name: '确认改写此处', exact: true })
  const apply = button('确认改写', review)
  const composingClick = async control => {
    await control.evaluate(el => {
      el.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
      el.click()
      el.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }))
    })
  }
  // Enter changes the active control. Its auto-repeat must not replace
  // the selected suggestion or draft with line breaks in the new field.
  const enterEdit = async (trigger, expected) => {
    await trigger.focus()
    await page.keyboard.down('Enter')
    await field.waitFor()
    await page.keyboard.down('Enter')
    await page.keyboard.down('Enter')
    await page.keyboard.up('Enter')
    assert.equal(await field.inputValue(), expected)
  }
  const unchanged = async () => {
    assert.equal(count('save_document'), 0)
    assert.equal(count('stage_checkpoint'), 0)
    assert.deepEqual(await read(), initial)
  }

  const remember = page.getByRole('checkbox', { name: '重开项目时回到停笔处', exact: true })
  const enabled = await remember.isChecked()
  await compare()
  await pick((first + second).replace('港。钟楼', '山村'))
  await marks('港。钟楼', '山村')
  assert.ok(!await rewrite.isVisible() || await rewrite.isDisabled())
  await pick(reference)
  await dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' }).check()
  const viewport = page.viewportSize()
  await page.setViewportSize({ width: 750, height: 510 })
  await enterEdit(rewrite, '四')
  const limit = '潮'.repeat(142) + '𠮷'
  assert.equal(limit.length, 144)
  // The leading combining mark would join the preceding 了. Appending
  // one more unit to a full preview must not silently submit a prefix.
  for (const invalid of ['', '三', limit + '山', '北\u202e风', '\u0301']) {
    await field.fill(invalid)
    if (await next.isVisible() && await next.isEnabled()) await next.click()
    assert.ok(await field.isVisible() && !await apply.isVisible(), 'invalid rewrite reached confirmation')
  }
  // On a compact screen the preview and confirm controls can overlap
  // between steps. A second click near the leading edge must not arm a save.
  await field.fill(limit)
  const box = await next.boundingBox()
  await next.dblclick({ position: { x: box.width / 8, y: box.height / 4 } })
  assert.ok((await review.textContent()).includes(limit))
  assert.ok(!await apply.evaluate(el => document.activeElement === el), 'double-click focused the write action')
  await enterEdit(button('返回修改', review), limit)
  await field.fill('五')
  await composingClick(next)
  assert.ok(await field.isVisible())
  await next.click()
  await composingClick(apply)
  assert.ok(await review.isVisible())
  await unchanged()
  console.log('PASS ambiguous range, empty and unchanged input, UTF-16 boundary, bidi, grapheme joins and IME')

  // Hold a real read reply. Repeated Escape must not tear down the
  // confirmation or the underlying review while verification is pending.
  await page.evaluate(() => {
    const send = window.testCommand
    window.testCommand = async (cmd, args) => {
      const reply = await send(cmd, args)
      if (cmd !== 'refresh_project') return reply
      window.testCommand = send
      return new Promise(resolve => { window.releaseRewrite = () => resolve(reply) })
    }
  })
  await apply.click()
  await page.waitForFunction(() => typeof window.releaseRewrite === 'function')
  for (let i = 0; i < 5; i++) {
    await page.keyboard.press('Escape')
    assert.ok(await review.isVisible(), 'lost pending confirmation on Escape ' + (i + 1))
  }
  await page.setViewportSize({ width: 880, height: 710 })
  await unchanged()
  console.log('PASS held Enter, double-click and repeated Escape preserve the draft and confirmation')

  // Release the verified edit, then abort its first SQLite transaction.
  await call('test_save_fault', { enabled: true })
  failing = true
  await page.evaluate(() => window.releaseRewrite())
  const at = first.indexOf('三')
  await selection(a, changed, at, '五')

  // Confirm can uncover the editor settings between two mouse presses.
  // Replay only the second press at the exposed checkbox, then click normally.
  await remember.scrollIntoViewIfNeeded()
  const toggle = await remember.boundingBox()
  await page.mouse.move(toggle.x + toggle.width / 2, toggle.y + toggle.height / 2)
  await page.mouse.down({ clickCount: 2 })
  await page.mouse.up({ clickCount: 2 })
  assert.equal(await remember.isChecked(), enabled, 'the second press toggled the writing preference')
  await selection(a, changed, at, '五')
  await remember.click()
  assert.equal(await remember.isChecked(), !enabled)
  await remember.setChecked(enabled)
  await page.setViewportSize(viewport)
  console.log('PASS a second press after confirmation preserves the selection and writing preference')

  await resume.click()
  await page.locator('.save-state.error').waitFor()
  assert.equal(await dialog.count(), 0)
  assert.equal(await area.inputValue(), lf(changed))
  assert.deepEqual(await read(), initial)
  await call('test_save_fault', { enabled: false })
  failing = false
  await resume.click()
  await marks('五', '四')
  const saved = await read()
  assert.equal(saved.revision, initial.revision + 1)
  assert.deepEqual(saved.chapters.map(c => c.text), [changed, second])
  await isolated(2)
  await button('关闭', dialog).click()
  await button('撤销改写').click()
  await selection(a, first, at, '三')
  await button('重做改写').click()
  await selection(a, changed, at, '五')
  console.log('PASS failed save leaves the draft editable, retry saves once, ending review preserves rewrite undo/redo')

  // Authors can still use the ordinary adoption flow to delete a word.
  const shorter = changed.replace('五', '')
  await compare()
  await pick(shorter + second)
  await marks('五', '')
  await adopt.click()
  await confirm.click()
  await selection(a, shorter, at, '')
  await button('撤销采纳').waitFor()
  await resume.click()
  await pick(shorter + second, 'match')
  const deleted = await read()
  assert.deepEqual(deleted.chapters.map(c => c.text), [shorter, second])

  // A custom insertion belongs to a zero-width gap. A concurrent change
  // outside that chapter must invalidate the entire saved comparison.
  await pick(reference)
  await marks('', '四')
  await rewrite.click()
  await field.fill('七')
  await next.click()
  await apply.waitFor()
  const concurrent = second + '另一次写入。'
  await write(b, concurrent, deleted.revision)
  const attempts = count('save_document')
  await apply.click()
  await review.getByRole('alert').waitFor()
  assert.equal(count('save_document'), attempts)
  assert.equal(await area.inputValue(), lf(shorter))
  await button('取消', review).click()
  await button('关闭', dialog).click()
  const after = await read()
  assert.equal(after.revision, deleted.revision + 1)
  assert.deepEqual(after.chapters.map(c => c.text), [shorter, concurrent])
  await isolated(5)
  console.log('PASS ordinary deletion remains available and a stale insertion cannot overwrite a newer sibling revision')
}, { timeoutMs: 20000, expectedError: (cmd, code) => failing && cmd === 'save_document' && code === 'MIGRATION_SQL_FAILED' })
