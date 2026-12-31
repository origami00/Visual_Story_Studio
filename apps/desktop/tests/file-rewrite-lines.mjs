// The draft and the main textarea show three identical line breaks. Delete
// just the first CRLF in the draft and put it back later in the editor.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const first = '值夜记录。\r\n她补上一句。旧。灯亮了。\r\n'
const second = '雾气散去，船驶入港湾。\n'
const other = '𠮷\r\n\n\r尾'
const own = '𠮷\n\r尾'

await runStudio(async context => {
  const { page } = context
  const { a, b, dialog, area, compare, pick, button, marks, selection, read, initial, reopen, isolated } =
    await adoptionFixture(context, first, second)
  const edit = page.getByRole('dialog', { name: '自行改写此处' })
  const draft = edit.getByRole('textbox', { name: '改写内容' })
  const review = page.getByRole('dialog', { name: '确认改写此处' })
  const checkPreview = async raw => {
    assert.equal(await draft.inputValue(), lf(raw))
    await button('预览改写', edit).click()
    await review.waitFor()
    assert.equal((await review.locator('mark').allTextContents()).at(-1), raw)
  }
  const saved = async text => {
    await area.press('Control+s')
    await page.locator('.save-state.clean').waitFor()
    assert.deepEqual((await read()).chapters.map(c => [c.id, c.text]), [[a, text], [b, second]])
  }
  const final = first.replace('旧', other)
  await compare()
  await pick(final + second)
  await marks('旧', other)
  await button('自行改写', dialog).click()
  await draft.evaluate(el => el.setSelectionRange(3, 3))
  await draft.press('Backspace')
  await checkPreview(own)
  await button('返回修改', review).click()
  await draft.press('Control+z')
  await checkPreview(other)
  await button('返回修改', review).click()
  await draft.press('Control+y')

  // A refused clipboard must neither truncate nor invalidate a valid draft.
  const refused = await draft.evaluate(el => {
    const data = new DataTransfer()
    data.setData('text/plain', '字'.repeat(145))
    return !el.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }))
  })
  assert.ok(refused)
  await edit.getByRole('status').filter({ hasText: '未粘贴' }).waitFor()
  await checkPreview(own)
  assert.deepEqual(await read(), initial)
  console.log('PASS preview, undo, redo and oversized paste preserve the exact remaining LF and CR')

  await button('确认改写', review).click()
  const changed = first.replace('旧', own)
  const start = lf(changed).indexOf('𠮷')
  await selection(a, changed, start, lf(own))
  await saved(changed)
  await area.evaluate((el, at) => el.setSelectionRange(at, at), start + 2)
  await area.press('Enter')
  await saved(final)
  await reopen()
  assert.equal((await read()).chapters.find(c => c.id === a).text, final)
  await compare()
  await pick(final + second, 'match')
  await dialog.getByText('正文一致', { exact: true }).waitFor()
  await isolated(2)
  console.log('PASS Enter restores the CRLF at the caret and a fresh comparison after reopening is identical')
}, { timeoutMs: 20000 })
