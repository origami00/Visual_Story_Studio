// P0-06-COMPARE-SESSION-TRIAL. Use one read-only reference for a sequence
// of edits. Read each revision from Rust because the editor folds CR and CRLF.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const first = '雾灯闪了三下。\r\n潮声未歇，船已离港。\r\n她把最后一封信藏在舷窗边的木箱里。\n'
const second = '远处的书箱。\r\n𠮷野读到了 e\u0301 的回音。\r钟楼里的灯熄灭了。\n'
const revised = second.replace('e\u0301', 'o\u0308')
const longer = first.replace('三', '十二')
const final = longer.replace('木', '铁')

await runStudio(async context => {
  const { page } = context
  const { a, b, initial, read, reopen, button, area, dialog, prompt, adopt, confirm, resume,
    compare, pick, marks, selection, isolated } = await adoptionFixture(context, first, second)
  const keep = dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' })
  const saved = async (offset, left, right) => {
    const work = await read()
    assert.equal(work.revision, initial.revision + offset)
    assert.deepEqual(work.chapters.map(c => [c.id, c.text]), [[a, left], [b, right]])
  }
  const again = async (state = 'different') => {
    await resume.click()
    await dialog.getByTestId('file-comparison').and(page.locator('[data-state=' + state + ']')).waitFor()
    assert.match(await dialog.innerText(), /上次选稿副本/u)
    await isolated(1)
  }
  const accept = async (id, text, part) => {
    await adopt.click()
    await confirm.click()
    await selection(id, text, lf(text).indexOf(part), part)
  }

  // Compare two chapters with identical titles in the opposite order.
  await compare()
  await button('自选章节', dialog).click()
  await button('上移第 2 章 · ' + initial.chapters[1].title, dialog).click()
  await pick(revised + final)
  await marks('e\u0301', 'o\u0308')
  assert.ok(!await keep.isChecked())
  await keep.check()
  await accept(b, revised, 'o\u0308')
  await page.locator('.save-state.clean').waitFor()
  await saved(1, first, revised)
  await area.press('Control+z')
  await button('重做采纳').waitFor()
  await page.locator('.save-state.clean').waitFor()
  await saved(2, first, second)
  await area.press('Control+y')
  await button('撤销采纳').waitFor()
  await again()
  await saved(3, first, revised)
  await marks('三', '十二')
  assert.ok(await keep.isChecked())
  console.log('PASS reversed namesakes, undo and redo preserve the chosen reference and saved mixed line endings')

  await adopt.click()
  assert.match(await prompt.innerText(), /上次选稿副本/u)
  await button('取消', prompt).click()
  await marks('三', '十二')
  await accept(a, longer, '十二')
  await again()
  await saved(4, longer, revised)
  await marks('木', '铁')
  assert.ok(await button('下一处', dialog).isDisabled())
  await button('回正文修改', dialog).click()
  await selection(a, longer, lf(longer).indexOf('木'), '木')
  await page.keyboard.insertText('铁')
  await again('match')
  await saved(5, final, revised)
  assert.equal(await adopt.count(), 0)
  await button('关闭', dialog).click()
  await dialog.waitFor({ state: 'hidden' })
  assert.equal(await resume.count(), 0)
  await reopen()
  await saved(5, final, revised)
  await compare()
  await isolated(1)
  console.log('PASS one pick, cross-chapter adoption, shifted manual selection, exact match and clean reopen')

  // Discarding the reference is independent of the last reversible edit.
  const next = final.replace('十二', '九')
  await pick(next + revised)
  await marks('十二', '九')
  await keep.check()
  await accept(a, next, '九')
  await button('结束对照').click()
  await selection(a, next, next.indexOf('九'), '九')
  assert.equal(await resume.count(), 0)
  await page.locator('.save-state.clean').waitFor()
  await saved(6, next, revised)
  await button('撤销采纳').click()
  await selection(a, final, final.indexOf('十二'), '十二')
  await button('重做采纳').click()
  await selection(a, next, next.indexOf('九'), '九')
  assert.equal(await resume.count(), 0)
  await compare()
  await isolated(2)
  console.log('PASS ending review preserves focus, saved adoption and undo/redo without reviving the reference')
}, { timeoutMs: 15000 })
