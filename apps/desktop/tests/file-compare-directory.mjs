// P0-06-COMPARE-DIRECTORY-TRIAL. The directory locates differences,
// never writes text or silently replaces the pending review position.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture } from './file-adoption-fixture.mjs'

const title = '南岸灯塔'
const edits = { 1: ['晴', '雨'], 3: ['风雪', '雷鸣'], 11: ['薄雾', '星光'], 21: ['小雨', '大雪'], 22: ['微风', '阵雨'] }
const notes = Array.from({ length: 23 }, (_, i) => (edits[i + 1] ?? ['阴', '晴']).map(mark =>
  '值夜人记下第 ' + (i + 1) + ' 次观测结果：' + mark + '。船队按时出发。\r\n'))
const first = notes.slice(0, 10).map(([text]) => text).join('')
const second = notes.slice(10).map(([text]) => text).join('')
const reference = notes.map(([, text]) => text).join('')

await runStudio(async context => {
  const { page } = context
  const { b, initial, read, reopen, call, button, dialog, adopt, compare, pick, marks, count, isolated } =
    await adoptionFixture(context, first, second)
  await call('edit_chapters', { documentId: initial.documentId, chapterId: b, expectedRevision: initial.revision,
    commandId: randomUUID(), action: { kind: 'rename', title } })
  await reopen()
  const before = await read()
  const open = button('差异目录', dialog)
  const directory = page.getByRole('dialog', { name: '差异目录', exact: true })
  const search = directory.getByRole('searchbox', { name: '查找差异' })
  const keep = button('保留原文', dialog)
  const pending = button('查看待核对', dialog)
  const restore = button('恢复待核对', dialog)
  const row = n => directory.getByRole('button', { name: new RegExp('^第 ' + n + ' 处，', 'u') })
  const found = n => directory.getByRole('status').filter({ hasText: '找到 ' + n + ' 处' }).waitFor()
  const find = async (query, total) => {
    await search.fill(query)
    await found(total)
  }
  const filter = async (name, total) => {
    await button(name, directory).click()
    await found(total)
  }
  const show = async current => {
    await open.click()
    await search.and(page.locator(':focus')).waitFor()
    await found(23)
    assert.equal(await row(current).getAttribute('aria-current'), 'true')
  }
  const back = async n => {
    await directory.waitFor({ state: 'hidden' })
    await marks(...edits[n])
  }

  // Pressing a key in the directory can move focus to its opener. Its
  // auto-repeat must not reopen the directory or dismiss the comparison.
  const hold = async (key, n) => {
    await page.keyboard.down(key)
    await back(n)
    await page.keyboard.down(key)
    await page.keyboard.down(key)
    await page.keyboard.up(key)
    assert.ok(!await directory.isVisible() && await dialog.isVisible(), key + ' repeated into the comparison')
    await marks(...edits[n])
  }

  await compare()
  await button('连续范围', dialog).click()
  await button('应用范围', dialog).click()
  await pick(reference)
  await dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' }).check()
  await keep.click()
  await page.keyboard.press('F7')
  await marks(...edits[3])
  await show(3)
  // Move over a page boundary in both directions and visit the short
  // final page. No navigation here should move the review underneath.
  for (const [key, n] of [['ArrowUp', 10], ['ArrowDown', 11], ['ArrowUp', 10],
    ['PageDown', 11], ['PageDown', 21], ['PageUp', 11]]) {
    await page.keyboard.press(key)
    await row(n).and(page.locator(':focus')).waitFor()
  }
  await page.keyboard.press('F7')
  await hold('Escape', 3)
  assert.ok(await open.evaluate(el => document.activeElement === el))
  console.log('PASS arrows and paging cross both boundaries, Escape returns to the same pending comparison')

  // On narrower screens a double-click on a row can land its second press
  // on a number spinner underneath. Replay that press relative to the input
  // so this regression does not depend on the two dialogs' exact positions.
  await show(3)
  await row(3).click()
  await back(3)
  const end = dialog.getByRole('spinbutton', { name: '结束章序' })
  const box = await end.boundingBox()
  await page.mouse.move(box.x + box.width - 14, box.y + box.height * .75)
  await page.mouse.down({ clickCount: 2 })
  await page.mouse.up({ clickCount: 2 })
  assert.equal(await end.inputValue(), '2')
  assert.ok(await button('查看已保留', dialog).isVisible())
  await marks(...edits[3])
  console.log('PASS the second press over a chapter spinner preserves the comparison and its kept decision')

  await show(3)
  await find(title, 13)
  assert.ok(await row(11).isVisible() && !await row(1).isVisible())
  await find('值夜人', 0) // unchanged context appears in every line
  await search.press('Enter')
  assert.ok(await directory.isVisible())
  for (const query of edits[11]) {
    await find(query, 1)
    assert.ok(await row(11).isVisible())
  }
  await row(11).press('Control+f')
  await page.keyboard.insertText('＃２１')
  assert.equal(await search.inputValue(), '＃２１')
  await row(21).waitFor()
  await hold('Enter', 21)
  await keep.click()
  await marks(...edits[22])
  console.log('PASS chapter titles and both marked texts are searchable, Ctrl+F and full-width ordinals select a global row')

  await show(22)
  await filter('已保留', 2)
  assert.ok(await row(1).isVisible() && await row(21).isVisible())
  await find('＃２１', 1)
  await filter('待核对', 0)
  await filter('全部', 1)
  await row(21).click()
  await back(21)
  assert.ok(await restore.isVisible() && !await adopt.isVisible())
  assert.ok(await dialog.evaluate(el => el.contains(document.activeElement)))
  await pending.click()
  await marks(...edits[22])

  // Looking at a kept row is reversible. Explicitly restoring it places
  // it back in the pending list at its original location.
  await show(22)
  await filter('已保留', 2)
  await row(21).click()
  await back(21)
  await restore.click()
  await marks(...edits[21])
  await page.keyboard.press('F7')
  await marks(...edits[22])
  await show(22)
  await filter('已保留', 1)
  assert.ok(await row(1).isVisible())
  await filter('待核对', 22)
  await find('＃２１', 1)
  await search.press('Escape')
  await back(22)
  assert.equal(count('save_document'), 0)
  assert.equal(count('stage_checkpoint'), 0)
  assert.deepEqual(await read(), before)
  await isolated(1)
  console.log('PASS filtering, inspecting and restoring kept text preserve the pending order with no writes or repick')

  await end.press('ArrowDown')
  assert.equal(await end.inputValue(), '1')
  assert.ok(!await open.isVisible())
}, { timeoutMs: 20000 })
