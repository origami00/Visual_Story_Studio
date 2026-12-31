// P0-06-COMPARE-FILTER-TRIAL. A later namesake chapter starts inside
// the grouped tail. Directory filters must never renumber its changes.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const first = '雾灯闪了三下。\r\n' + Array.from({ length: 104 }, (_, i) =>
  '第 ' + (i + 1) + ' 号航标，天气阴' + (i % 2 ? '，' : '。') + '船队照常出港。\r\n').join('')
const second = '钟楼里的灯已经熄灭，港边只剩薄雾。\r\n𠮷野把旧地图收了起来。\n他拉开舱门。' +
  '值班表上写着 7 号。\r\n他看到了渔船，天已放晴。\n票根盖章后就能上船。终于靠岸！'
const inserted = second.replace('拉开', '悄悄拉开')
const reference = first.replaceAll('阴。', '晴。').replaceAll('阴，', '阴。') + '前夜。' + inserted
  .replace('薄雾', '星辉').replace('旧', '').replace(' 7', '\t7')
  .replace('渔船，', '渔船。').replace('票根盖章', '票根　盖章').replace('！', '')

await runStudio(async context => {
  const { page } = context
  const { a, b, initial, read, button, dialog, adopt, confirm, resume, compare, pick, marks,
    selection, count, isolated } = await adoptionFixture(context, first, second)
  const open = button('差异目录', dialog)
  const keep = button('保留原文', dialog)
  const list = page.getByRole('dialog', { name: '差异目录', exact: true })
  const close = button('关闭目录', list)
  const search = list.getByRole('searchbox', { name: '查找差异' })
  const chapter = list.getByRole('combobox', { name: '筛选章节', exact: true })
  const type = list.getByRole('combobox', { name: '差异类型', exact: true })
  const [one, two] = initial.chapters.map((c, i) => '第 ' + (i + 1) + ' 章 · ' + c.title)
  const all = button('全部', list), pending = button('待核对', list), kept = button('已保留', list)
  const rows = list.getByRole('button', { name: /^第 \d+ 处，/u })
  const label = select => select.evaluate(el => el.selectedOptions[0].label)
  const matches = async (...expected) => {
    await list.getByRole('status').filter({ hasText: '找到 ' + expected.length + ' 处' }).waitFor()
    assert.deepEqual(await rows.evaluateAll(items => items.map(el =>
      Number(el.getAttribute('aria-label').match(/\d+/u)[0]))), expected)
  }
  const counts = async (total, retained = 0) => {
    const numbers = await Promise.all([all, pending, kept].map(async item =>
      Number((await item.innerText()).match(/\d+/u)?.[0])))
    assert.deepEqual(numbers, [total, total - retained, retained])
  }
  const show = async (name = '全部章节', kind = '全部类型') => {
    await open.click()
    assert.deepEqual([await label(chapter), await label(type)], [name, kind])
    assert.equal(await all.getAttribute('aria-pressed'), 'true')
    assert.equal(await search.inputValue(), '')
  }

  await compare()
  await pick(reference)
  await dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' }).check()
  await show()
  assert.deepEqual(await chapter.evaluate(el => Array.from(el.options, option => option.label)), ['全部章节', one, two])
  await chapter.selectOption({ label: two })
  await matches()
  await counts(0)
  await type.selectOption({ label: '替换' })
  await pending.click()
  await search.fill('星辉')
  await button('展开后续', list).click()
  await matches(106)
  assert.equal(await label(chapter), two)
  assert.equal(await label(type), '替换')
  assert.equal(await pending.getAttribute('aria-pressed'), 'true')
  assert.equal(await search.inputValue(), '星辉')
  await counts(3)
  await rows.click()
  await marks('薄雾', '星辉')
  await keep.click()
  await marks('旧', '')
  console.log('PASS a later namesake is selectable before expansion, all filters survive and resolve to change 106')

  // Only chapter and kind should survive reopening the directory.
  await show(two, '替换')
  await matches(106, 109, 110)
  await counts(3, 1)
  await chapter.selectOption({ label: one })
  await counts(104)
  await close.click()
  await show(one, '替换')
  await chapter.selectOption({ label: two })
  await type.selectOption({ label: '全部类型' })
  await counts(8, 1)
  // A typographic change is also an insertion, deletion or replacement.
  for (const [kind, ids] of [
    ['插入', [105, 108, 111]], ['删除', [107, 112]], ['仅空白', [109, 111]],
    ['仅标点', [110, 112]], ['跨章或章界', [105]], ['替换', [106, 109, 110]],
  ]) {
    await type.selectOption({ label: kind })
    await matches(...ids)
    await counts(ids.length, ids.includes(106) ? 1 : 0)
  }
  await kept.click()
  await matches(106)
  await search.fill('＃１０９')
  await matches()
  await counts(3, 1)
  await pending.click()
  await matches(109)
  await counts(3, 1)
  await button('清除筛选', list).click()
  await list.getByRole('status').filter({ hasText: '找到 112 处' }).waitFor()
  await counts(112, 1)
  await close.click()
  await marks('旧', '')
  await page.keyboard.press('Shift+F7')
  await marks('', '前夜。')
  for (const action of [keep, adopt, button('自行改写', dialog)]) {
    assert.ok(!await action.isVisible() || await action.isDisabled())
  }
  await page.keyboard.press('F7')
  await marks('旧', '')
  assert.deepEqual(await read(), initial)
  assert.equal(count('save_document'), 0)
  assert.equal(count('stage_checkpoint'), 0)
  console.log('PASS overlapping types, state subtotals and reset preserve global navigation and the read-only chapter seam')

  await show()
  await chapter.selectOption({ label: two })
  await type.selectOption({ label: '插入' })
  await search.fill('悄悄')
  await matches(108)
  await rows.click()
  await marks('', '悄悄')
  await adopt.click()
  await confirm.click()
  await selection(b, inserted, lf(inserted).indexOf('悄悄'), '悄悄')
  await resume.click()
  await marks(' ', '\t')
  await show(two, '插入')
  await matches(105, 110)
  await counts(2)
  await type.selectOption({ label: '全部类型' })
  await counts(7, 1)
  await kept.click()
  await matches(106)
  const saved = await read()
  assert.equal(saved.revision, initial.revision + 1)
  assert.deepEqual(saved.chapters.map(c => [c.id, c.text]), [[a, first], [b, inserted]])
  assert.equal(count('save_document'), 1)
  await isolated(1)
  console.log('PASS the saved comparison reopens the same scope with fresh counts and the next pending change')

  // Even rows are punctuation changes. #84 is the 42nd match on page five.
  await all.click()
  await chapter.selectOption({ label: one })
  await type.selectOption({ label: '仅标点' })
  await search.fill('＃８４')
  await matches(84)
  await rows.click()
  await show(one, '仅标点')
  await counts(52)
  const current = list.getByRole('button', { name: /^第 84 处，/u })
  assert.equal(await current.getAttribute('aria-current'), 'true')
  await close.click()
  await page.keyboard.press('F7')
  await marks('阴', '晴')
  await show(one, '仅标点')
  // #85 falls outside the scope. Show its next match or the first page.
  assert.ok(await list.getByRole('button', { name: /^第 (2|86) 处，/u }).isVisible())
  await chapter.selectOption({ label: two })
  await close.click()
  await pick(null)
  await show(two, '仅标点')
  await matches(109, 111)
  await close.click()
  await pick(first + second)
  await show()
  await matches(1)
  assert.deepEqual(await read(), saved)
  await isolated(3)
  console.log('PASS scoped pages follow global changes, cancelling keeps the scope and a fresh pick clears it')
}, { timeoutMs: 20000 })
