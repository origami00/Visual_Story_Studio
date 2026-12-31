// P0-06-COMPARE-SESSION-TRIAL. Keep the copy private and scoped to one
// explicit review. Stale revisions and failed saves must block continuation.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const first = '雾灯闪了三下。\r\n潮声未歇，船已离港。'
const second = '钟楼里的灯熄灭了。\n'
const changed = first.replace('三', '四')
const privateLine = '这句只存在于外部稿。'
const draft = changed + second + privateLine
let failing = false

await runStudio(async context => {
  const { page } = context
  const { a, b, initial, call, read, write, button, area, dialog, adopt, confirm, resume,
    compare, pick, marks, selection, isolated } = await adoptionFixture(context, first, second)
  const keep = dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' })
  const result = dialog.getByTestId('file-comparison')
  const edit = async () => {
    await button('回正文修改', dialog).click()
    await selection(a, first, first.indexOf('三'), '三')
  }
  const checkPrivate = async picks => {
    await isolated(picks)
    const evidence = await page.evaluate(() => JSON.stringify([localStorage, sessionStorage, window.outgoing]))
    for (const token of [privateLine, '潮痕.txt']) assert.ok(!evidence.includes(token))
  }
  // Only text explicitly adopted by the writer may return to the native
  // service. The test picker decode itself is a separate fixture request.
  await page.evaluate(() => {
    const send = window.testCommand
    window.outgoing = []
    window.testCommand = (cmd, args) => {
      window.outgoing.push(args)
      return send(cmd, args)
    }
  })

  await compare()
  await pick(draft)
  assert.ok(!await keep.isChecked())
  await edit()
  await compare(true)
  await pick(draft)
  await keep.check()
  await edit()
  await resume.click()
  await marks('三', '四')
  await pick(null)
  await marks('三', '四')
  assert.ok(await keep.isChecked())
  await checkPrivate(3)
  // Replacing a copy, even with another file of the same name, does not
  // carry the previous permission over to the newly selected text.
  await pick(first + second, 'match')
  await pick(first.replace('三', '五') + second)
  await marks('三', '五')
  assert.ok(!await keep.isChecked())
  await keep.check()
  await edit()
  await resume.click()
  await marks('三', '五')
  await keep.uncheck()
  await edit()
  await compare(true)
  await checkPrivate(5)
  console.log('PASS default off, cancelled picker preserves copy, replacement and explicit opt-out require a fresh selection')

  await pick(draft)
  await keep.check()
  await edit()
  await button('下一章').click()
  await page.waitForFunction(id => document.querySelector('textarea.prose')?.dataset.document === id, b)
  assert.equal(await resume.count(), 0)
  await compare()
  await pick(draft.replace('歇', '停'))
  await keep.check()
  await page.keyboard.press('F7')
  await marks('歇', '停')
  await button('保留原文', dialog).click()
  await marks('', privateLine)
  await page.keyboard.press('Shift+F7')
  await marks('三', '四')
  await adopt.click()
  await call('test_save_fault', { enabled: true })
  failing = true
  await confirm.click()
  await selection(a, changed, changed.indexOf('四'), '四')
  await resume.click()
  await page.locator('.save-state.error').waitFor()
  assert.equal(await dialog.count(), 0)
  assert.equal(await area.inputValue(), lf(changed))
  assert.deepEqual(await read(), initial)
  await checkPrivate(7)
  await call('test_save_fault', { enabled: false })
  failing = false
  await resume.click()
  await marks('', privateLine)
  assert.ok(await keep.isChecked())
  await button('查看已保留', dialog).click()
  await marks('歇', '停')
  await button('查看待核对', dialog).click()
  await marks('', privateLine)
  const saved = await read()
  assert.equal(saved.revision, initial.revision + 1)
  assert.deepEqual(saved.chapters.map(c => c.text), [changed, second])
  await checkPrivate(7)
  console.log('PASS chapter switch retires the review, SQLite save failure blocks it, retry retains decisions and saves only adopted text')

  await button('回正文修改', dialog).click()
  await selection(b, second, lf(second).length, '')
  const concurrent = changed + '另一处保存。'
  await write(a, concurrent, saved.revision)
  await resume.click()
  await dialog.getByRole('alert').waitFor()
  assert.equal(await result.count(), 0)
  assert.equal(await adopt.count(), 0)
  assert.ok(!(await dialog.innerText()).includes(privateLine))
  await button('关闭', dialog).click()
  await dialog.waitFor({ state: 'hidden' })
  assert.equal(await resume.count(), 0)
  const updated = await read()
  assert.equal(updated.revision, saved.revision + 1)
  assert.deepEqual(updated.chapters.map(c => c.text), [concurrent, second])
  await checkPrivate(7)
  console.log('PASS external save invalidates the resumed comparison, unadopted text stays out of storage and commands')
}, { timeoutMs: 15000, expectedError: (cmd, code) => failing && cmd === 'save_document' && code === 'MIGRATION_SQL_FAILED' })
