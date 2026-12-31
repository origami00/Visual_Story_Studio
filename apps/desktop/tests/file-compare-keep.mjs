// P0-06-KEEP-ORIGINAL-TRIAL. A decision affects this review only. Two
// namesake chapters have the same replacement, with unrelated kept text.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const first = '雾灯闪了三下。\r\n过了桥，她才从口袋里掏出旧船票。\n'
const second = '钟楼里的灯亮了三次。\r她把回信藏进了书里，明早会是晴天。\r\n'
const left = first.replace('三', '十二')
const right = second.replace('三', '十二')
const reference = left.replace('旧', '新') + right.replace('晴', '雨')

await runStudio(async context => {
  const { page } = context
  const { a, b, initial, read, reopen, button, dialog, adopt, confirm, resume, compare, pick,
    marks, selection, count, isolated } = await adoptionFixture(context, first, second)
  const reuse = dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' })
  const keep = button('保留原文', dialog)
  const kept = button('查看已保留', dialog)
  const pending = button('查看待核对', dialog)
  const restore = button('恢复待核对', dialog)
  const counts = async (todo, done) => {
    // The active list shows a position followed by the total.
    assert.equal((await pending.innerText()).match(/\d+/gu)?.at(-1), String(todo))
    assert.equal((await kept.innerText()).match(/\d+/gu)?.at(-1), String(done))
  }
  const replacement = async number => {
    await marks('三', '十二')
    assert.ok((await dialog.getByTestId('file-comparison').innerText()).includes('第 ' + number + ' 章'))
  }
  const apply = async (id, text) => {
    await adopt.click()
    await confirm.click()
    await selection(id, text, lf(text).indexOf('十二'), '十二')
  }
  const saved = async (revision, one, two) => {
    const work = await read()
    assert.equal(work.revision, initial.revision + revision)
    assert.deepEqual(work.chapters.map(c => [c.id, c.text]), [[a, one], [b, two]])
  }
  const reviewed = async () => {
    await dialog.getByText('已核对全部差异', { exact: true }).waitFor()
    assert.doesNotMatch(await dialog.innerText(), /正文一致/u)
    assert.ok(!await adopt.isVisible())
    await counts(0, 2)
  }

  await compare()
  await pick(reference)
  await replacement(1)
  assert.ok(!await keep.isVisible() || await keep.isDisabled())
  await reuse.check()
  await page.keyboard.press('F7')
  await marks('旧', '新')
  // The second mouse press must not focus the action for an unseen
  // change. Enter immediately after the double click must leave it pending.
  await keep.dblclick()
  await replacement(2)
  await page.keyboard.press('Enter')
  await replacement(2)
  await counts(3, 1)
  await page.keyboard.press('Shift+F7')
  await replacement(1)
  await page.keyboard.press('F7')
  await replacement(2)
  await page.keyboard.press('F7')
  await marks('晴', '雨')
  await keep.click()
  await replacement(1)
  await counts(2, 2)
  assert.deepEqual(await read(), initial)
  assert.equal(count('save_document'), 0)
  assert.equal(count('stage_checkpoint'), 0)
  console.log('PASS keeping non-first changes skips them in both directions and wraps without touching the manuscript')

  // The first adoption shifts all subsequent editor positions. Undo it
  // after saving, then re-open the comparison using only the original pick.
  await apply(a, left)
  await page.locator('.save-state.clean').waitFor()
  await saved(1, left, second)
  await button('撤销采纳').click()
  await selection(a, first, first.indexOf('三'), '三')
  await resume.click()
  await replacement(1)
  await counts(2, 2)
  await saved(2, first, second)
  await apply(a, left)
  await resume.click()
  await replacement(2)
  await counts(1, 2)
  await saved(3, left, second)
  await apply(b, right)
  await resume.click()
  await reviewed()
  await saved(4, left, right)
  await isolated(1)
  console.log('PASS kept text survives undo and two length-changing adoptions, raw mixed line endings checked in SQLite')

  await kept.click()
  await page.keyboard.press('Shift+F7')
  await marks('旧', '新')
  await page.keyboard.press('F7')
  await marks('晴', '雨')
  await restore.click()
  await marks('晴', '雨')
  await counts(1, 1)
  // Holding Enter on the last item must leave the completion message
  // visible, even if focus moves to a button that can reopen the list.
  await keep.focus()
  await page.keyboard.down('Enter')
  await reviewed()
  await page.keyboard.down('Enter')
  await page.keyboard.down('Enter')
  await page.keyboard.up('Enter')
  assert.ok(await dialog.getByText('已核对全部差异', { exact: true }).isVisible())
  assert.equal(count('save_document'), 4)
  await button('关闭', dialog).click()
  await dialog.waitFor({ state: 'hidden' })
  await reopen()
  await saved(4, left, right)
  assert.equal(await resume.count(), 0)
  await compare()
  await pick(reference)
  await reuse.check()
  await marks('旧', '新')
  await page.keyboard.press('F7')
  await marks('晴', '雨')
  await isolated(2)
  console.log('PASS reviewed differs from identical, one change can be restored, reopen keeps only the adopted text')
}, { timeoutMs: 15000 })
