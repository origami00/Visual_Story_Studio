// P0-06-COMPARE-EXPAND-TRIAL. Split a grouped tail in place, then adopt
// beyond both original page boundaries in the second namesake chapter.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const colors = {
  1: ['青', '橙'], 2: ['银', '金'], 3: ['白', '紫'], 100: ['蓝', '红'], 101: ['黄', '橙'],
  300: ['淡', '强'], 301: ['灰', '深蓝'], 302: ['紫', '绿'],
}
function chapter(from, through, changes = 0) {
  const head = from === 1 ? '雾灯闪了三下。\r\n' : '钟楼里的灯熄灭了。\n'
  return head + Array.from({ length: through - from + 1 }, (_, i) => {
    const n = from + i
    const [old, next] = colors[n] ?? ['暖', '冷']
    return '第 ' + n + ' 号航标亮起' + (n <= changes ? next : old) + '光。𠮷野记下水位。' + (n % 2 ? '\r\n' : '\n')
  }).join('')
}
const first = chapter(1, 100), second = chapter(101, 312)
const reference = changes => chapter(1, 100, changes) + chapter(101, 312, changes)

await runStudio(async context => {
  const { page } = context
  const { a, b, initial, read, button, dialog, adopt, confirm, resume, compare, pick,
    marks, selection, count, isolated } = await adoptionFixture(context, first, second)
  const result = dialog.getByTestId('file-comparison')
  const reuse = dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' })
  const expand = button('展开后续', dialog)
  const cancel = button('取消展开', dialog)
  const keep = button('保留原文', dialog)
  const kept = button('查看已保留', dialog)
  const pending = button('查看待核对', dialog)
  const open = button('差异目录', dialog)
  const list = page.getByRole('dialog', { name: '差异目录', exact: true })
  const search = list.getByRole('searchbox', { name: '查找差异' })
  const row = n => list.getByRole('button', { name: new RegExp('^第 ' + n + ' 处，', 'u') })
  const region = name => list.getByRole('region', { name, exact: true })
  const original = region('已保存正文片段')
  const suggested = region('外部稿片段')
  const progress = (at, total, scope = result) => scope.filter({
    hasText: new RegExp('(?:^|\\D)' + at + '\\s*/\\s*' + total + '(?!\\d)', 'u'),
  }).waitFor()
  const grouped = async number => {
    await open.click()
    await search.fill('#' + number)
    await row(number).waitFor()
    assert.ok(!await original.isVisible() && !await suggested.isVisible())
    await row(number).click()
    await list.waitFor({ state: 'hidden' })
    assert.ok(await button('下一处', dialog).isDisabled())
    for (const action of [keep, adopt, button('自行改写', dialog)]) {
      assert.ok(!await action.isVisible() || await action.isDisabled(), 'grouped changes must remain read-only')
    }
  }
  const unchanged = async picks => {
    await isolated(picks)
    assert.equal(count('save_document'), 0)
    assert.equal(count('stage_checkpoint'), 0)
    assert.deepEqual(await read(), initial)
  }

  // Hold only the next calculation so cancellation never races a fast worker.
  const holdExpansion = () => page.evaluate(() => {
    const NativeWorker = window.Worker
    window.Worker = class extends NativeWorker {
      constructor(...args) {
        super(...args)
        if (!String(args[0]).includes('fileCompare.worker')) return
        window.Worker = NativeWorker
        this.addEventListener('message', event => event.stopImmediatePropagation(), { once: true })
      }
    }
  })

  await compare()
  await pick(reference(100))
  await progress(1, 100)
  assert.ok(!await expand.isVisible())
  await pick(reference(101))
  await dialog.getByText(/第 100 处合并/u).waitFor()
  assert.ok(await expand.isVisible(), 'the first grouped tail must offer expansion')
  await grouped(100)
  await expand.click()
  await progress(100, 101)
  await marks(...colors[100])
  assert.ok(!await expand.isVisible() && !await reuse.isChecked())
  await page.keyboard.press('F7')
  await marks(...colors[101])
  assert.ok(await button('下一处', dialog).isDisabled())
  await unchanged(2)
  console.log('PASS exactly 100 changes need no expansion, while 101 split across chapters at the grouped position')

  await pick(reference(312))
  await progress(1, 100)
  await reuse.check()
  await keep.click()
  await marks(...colors[2])
  await page.keyboard.press('F7')
  await marks(...colors[3])

  for (const escape of [false, true]) {
    await holdExpansion()
    await expand.click()
    await cancel.waitFor()
    if (escape) await page.keyboard.press('Escape')
    else await cancel.click()
    await cancel.waitFor({ state: 'hidden' })
    await progress(2, 99, pending)
    await marks(...colors[3])
    assert.ok(await reuse.isChecked() && await expand.isEnabled())
  }
  await expand.click()
  await progress(2, 299, pending)
  await marks(...colors[3])
  await kept.click()
  await marks(...colors[1])
  await pending.click()
  await marks(...colors[3])
  await grouped(300)
  await expand.click()
  await progress(299, 311, pending)
  await marks(...colors[300])
  assert.ok(await reuse.isChecked() && !await expand.isVisible())
  await unchanged(3)
  console.log('PASS cancel, Escape and both expansion steps preserve the pending position and kept original')

  await page.keyboard.press('F7')
  await marks(...colors[301])
  await adopt.click()
  await confirm.click()
  const updated = second.replace('灰', '深蓝')
  await selection(b, updated, lf(updated).indexOf('深蓝'), '深蓝')
  await resume.click()
  await progress(300, 310, pending)
  await marks(...colors[302])
  await kept.click()
  await marks(...colors[1])
  await pending.click()
  await marks(...colors[302])
  const saved = await read()
  assert.equal(saved.revision, initial.revision + 1)
  assert.deepEqual(saved.chapters.map(c => [c.id, c.text]), [[a, first], [b, updated]])
  assert.equal(count('save_document'), 1)
  await isolated(3)
  await button('关闭', dialog).click()
  await dialog.waitFor({ state: 'hidden' })
  assert.equal(await resume.count(), 0)
  await compare()
  await pick(reference(312))
  await progress(1, 100)
  await marks(...colors[1])
  assert.ok(await expand.isVisible() && !await reuse.isChecked() && !await kept.isVisible())
  console.log('PASS one adoption past 300 resumes at the next reference position, closing resets the review to 100')

  // Number 301 now points at beacon 302. Searching beyond the current
  // batch must not lose the query or show text from the grouped tail.
  await open.click()
  const todo = button('待核对', list)
  const more = button('展开后续', list)
  await todo.click()
  await search.fill('＃３０１')
  for (const total of [100, 300, 311]) {
    await list.getByRole('status').filter({ hasText: '找到 0 处' }).waitFor()
    assert.ok(!await original.isVisible() && !await suggested.isVisible())
    assert.ok(await more.isVisible(), 'the directory must offer expansion without leaving this search')
    if (total === 100) await holdExpansion()
    await more.click()
    if (total === 100) await button('取消展开', list).click()
    await todo.filter({ hasText: String(total) }).and(page.locator(':enabled')).waitFor()
    assert.equal(await todo.getAttribute('aria-pressed'), 'true')
    assert.equal(await search.inputValue(), '＃３０１')
  }
  assert.match(await row(301).getAttribute('aria-label'), /第 203 行/u)
  for (const [excerpt, color] of [[original, '紫'], [suggested, '绿']]) {
    assert.ok((await excerpt.textContent()).includes('第 302 号航标亮起' + color + '光'))
    // Scrolling either passage must not page the directory or lose the match.
    for (const key of ['ArrowDown', 'ArrowUp', 'PageDown', 'PageUp']) {
      await excerpt.press(key)
      assert.ok(await row(301).isVisible())
      assert.ok(await button('下一页', list).isDisabled())
    }
  }
  await row(301).click()
  await list.waitFor({ state: 'hidden' })
  await marks(...colors[302])
  assert.equal(count('save_document'), 1)
  assert.deepEqual(await read(), saved)
  await isolated(4)
  console.log('PASS searching across two directory expansions retains the filter and reveals matching local line and excerpts')
}, { timeoutMs: 20000 })
