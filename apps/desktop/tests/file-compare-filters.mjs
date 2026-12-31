// P0-06-COMPARE-FILTER-TRIAL. A later namesake chapter starts inside
// the grouped tail. Directory filters must never renumber its changes.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const first = '雾灯闪了三下。\r\n' + Array.from({ length: 104 }, (_, i) =>
  '第 ' + (i + 1) + ' 号航标，天气阴。船队照常出港。\r\n').join('')
const second = '钟楼里的灯已经熄灭，港边只剩薄雾。\r\n𠮷野把旧地图收了起来。\n他拉开舱门。' +
  '值班表上写着 7 号。\r\n他看到了渔船，天已放晴。\n票根盖章后就能上船。终于靠岸！'
const inserted = second.replace('拉开', '悄悄拉开')
const reference = first.replaceAll('阴', '晴') + '前夜。' + inserted
  .replace('薄雾', '星辉').replace('旧', '').replace(' 7', '\t7')
  .replace('渔船，', '渔船。').replace('票根盖章', '票根　盖章').replace('！', '')

await runStudio(async context => {
  const { page } = context
  const { a, b, initial, read, button, dialog, adopt, confirm, resume, compare, pick, marks,
    selection, count, isolated } = await adoptionFixture(context, first, second)
  const open = button('差异目录', dialog)
  const keep = button('保留原文', dialog)
  const list = page.getByRole('dialog', { name: '差异目录', exact: true })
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
  const defaults = async () => {
    assert.equal(await label(chapter), '全部章节')
    assert.equal(await label(type), '全部类型')
    assert.equal(await all.getAttribute('aria-pressed'), 'true')
    assert.equal(await search.inputValue(), '')
  }

  await compare()
  await pick(reference)
  await dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' }).check()
  await open.click()
  await search.waitFor()
  assert.ok(await chapter.isVisible(), 'chapter filtering must include chapters beyond the grouped tail')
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

  await open.click()
  await defaults()
  await counts(112, 1)
  await chapter.selectOption({ label: one })
  await counts(104)
  await chapter.selectOption({ label: two })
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
  await defaults()
  await counts(112, 1)
  await button('关闭目录', list).click()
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

  await open.click()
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
  await open.click()
  await defaults()
  await counts(111, 1)
  await kept.click()
  await matches(106)
  const saved = await read()
  assert.equal(saved.revision, initial.revision + 1)
  assert.deepEqual(saved.chapters.map(c => [c.id, c.text]), [[a, first], [b, inserted]])
  assert.equal(count('save_document'), 1)
  await isolated(1)
  console.log('PASS one filtered insertion affects only the selected chapter and resumes at the next pending change')
}, { timeoutMs: 20000 })
