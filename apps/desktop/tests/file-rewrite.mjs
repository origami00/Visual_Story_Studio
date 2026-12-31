// P0-06-REWRITE-TRIAL. The same suggestion appears in two namesakes.
// A custom replacement may affect only the occurrence actually previewed.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const first = '雾灯闪了三下。\r\n港口的天色渐渐暗了。\n'
const second = '钟楼里的灯熄灭了。\n𠮷野把桅杆上的锁扣擦干。\r\n北方的天色渐渐暗了。\r她把船票藏进旧书里。\n'
const reference = (first + second).replaceAll('暗', '亮').replace('旧', '新')
const discarded = '这句话只在预览中出现'
const prose = '沉下去。\n𠮷野反倒笑'
const changed = second.replace('暗', prose)

await runStudio(async context => {
  const { page } = context
  const { a, b, initial, read, reopen, button, area, dialog, adopt, confirm, resume,
    compare, pick, marks, selection, count, isolated } = await adoptionFixture(context, first, second)
  const keep = button('保留原文', dialog)
  const rewrite = button('自行改写', dialog)
  const edit = page.getByRole('dialog', { name: '自行改写此处', exact: true })
  const field = edit.getByRole('textbox', { name: '改写内容' })
  const next = button('预览改写', edit)
  const review = page.getByRole('dialog', { name: '确认改写此处', exact: true })
  const saved = async (offset, text) => {
    const work = await read()
    assert.equal(work.revision, initial.revision + offset)
    assert.deepEqual(work.chapters.map(c => [c.id, c.text]), [[a, first], [b, text]])
  }
  const verify = async (offset, text, selected) => {
    await selection(b, text, lf(text).indexOf(selected), selected)
    await area.press('Control+s')
    await page.locator('.save-state.clean').waitFor()
    await saved(offset, text)
  }

  // Observe the real arguments leaving the webview. An abandoned draft
  // should never reach a save, checkpoint, diagnostic or preference.
  await page.evaluate(token => {
    const send = window.testCommand
    window.leaked = []
    window.testCommand = (cmd, args) => {
      if (JSON.stringify(args).includes(token)) window.leaked.push(cmd)
      return send(cmd, args)
    }
  }, discarded)
  await compare()
  await pick(reference)
  await marks('暗', '亮')
  await dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' }).check()
  await keep.click()
  await marks('暗', '亮')
  await rewrite.click()
  assert.equal(await field.inputValue(), '亮')
  await field.fill(discarded)
  await next.click()
  assert.ok((await review.textContent()).includes(discarded))
  await button('取消', review).click()
  await marks('暗', '亮')
  await page.keyboard.press('F7')
  await marks('旧', '新')
  await rewrite.click()
  assert.equal(await field.inputValue(), '新')
  await button('取消', edit).click()
  await page.keyboard.press('Shift+F7')
  await marks('暗', '亮')
  console.log('PASS cancelling either step keeps the active difference and leaves the next suggestion untouched')

  await rewrite.click()
  assert.equal(await field.inputValue(), '亮')
  await button('用原文', edit).click()
  assert.equal(await field.inputValue(), '暗')
  await button('用外部稿', edit).click()
  assert.equal(await field.inputValue(), '亮')
  await field.fill('沉下去。')
  await next.click()
  await button('返回修改', review).click()
  assert.equal(await field.inputValue(), '沉下去。')
  await field.press('Control+End')
  await field.press('Enter')
  await page.keyboard.insertText('𠮷野反倒笑')
  assert.equal(await field.inputValue(), prose)
  await next.click()
  const preview = await review.textContent()
  assert.ok(preview.includes('暗') && preview.includes(prose) && !preview.includes(discarded))
  assert.deepEqual(await read(), initial)
  assert.equal(count('save_document'), 0)
  assert.equal(count('stage_checkpoint'), 0)
  await isolated(1)

  await button('确认改写', review).click()
  await verify(1, changed, prose)
  await button('撤销改写').waitFor()
  await area.press('Control+z')
  await verify(2, second, '暗')
  await button('重做改写').waitFor()
  await area.press('Control+y')
  await verify(3, changed, prose)
  assert.deepEqual(await page.evaluate(() => window.leaked), [])
  assert.ok(!await page.evaluate(token => JSON.stringify([localStorage, sessionStorage]).includes(token), discarded))
  console.log('PASS multiline preview, exact saved range, selection and shortcut undo/redo preserve raw CR, LF and CRLF')

  await resume.click()
  await marks(prose, '亮')
  await keep.click()
  await marks('旧', '新')
  await button('查看已保留', dialog).click()
  await marks('暗', '亮')
  await page.keyboard.press('F7')
  await marks(prose, '亮')
  await button('查看待核对', dialog).click()
  await marks('旧', '新')
  await adopt.click()
  await confirm.click()
  const final = changed.replace('旧', '新')
  await verify(4, final, '新')
  await button('撤销采纳').waitFor()
  assert.equal(await button('撤销改写').count(), 0)
  await resume.click()
  await dialog.getByText('已核对全部差异', { exact: true }).waitFor()
  assert.doesNotMatch(await dialog.innerText(), /正文一致/u)
  await button('关闭', dialog).click()
  await dialog.waitFor({ state: 'hidden' })
  await reopen()
  await saved(4, final)
  assert.equal(await area.inputValue(), lf(final))
  for (const action of [resume, button('撤销改写'), button('重做改写')]) assert.equal(await action.count(), 0)
  await isolated(1)
  console.log('PASS one pick, earlier kept text, custom wording, ordinary adoption and clean reopen')
}, { timeoutMs: 20000 })
