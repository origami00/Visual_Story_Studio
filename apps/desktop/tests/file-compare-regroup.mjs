// P0-06-COMPARE-EXPAND-TRIAL. Splitting the first change moves a kept
// original into a grouped tail. Only its exact match may recover the decision.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const first = '甲板上的脚步声，旧。雨落在外面的河堤上。\r\n'
const second = Array.from({ length: 98 }, (_, i) =>
  '【' + (i + 2) + '】钟声从夜色中传来，渡口的灯还是暗的。\n').join('') + '最后一班船驶过，江水很深。\r\n'
const reference = first.replace('旧', '晴风过桥') + second.replaceAll('暗', '亮').replace('深', '浅')
const custom = '红风过雪'
const changed = first.replace('旧', custom)

for (const optOut of [true, false]) {
  await runStudio(async context => {
    const { page } = context
    const { a, b, initial, read, button, dialog, adopt, resume, compare, pick, marks,
      selection, count, isolated } = await adoptionFixture(context, first, second)
    const reuse = dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' })
    const edit = page.getByRole('dialog', { name: '自行改写此处' })
    const preview = page.getByRole('dialog', { name: '确认改写此处' })
    const list = page.getByRole('dialog', { name: '差异目录' })
    const search = list.getByRole('searchbox', { name: '查找差异' })
    const expand = button('展开后续', dialog)
    const keep = button('保留原文', dialog)
    const rewrite = button('自行改写', dialog)
    const locate = async (n, state) => {
      await button('差异目录', dialog).click()
      await search.fill('#' + n)
      const row = list.getByRole('button', { name: new RegExp('^第 ' + n + ' 处，', 'u') })
      assert.match(await row.getAttribute('aria-label'), new RegExp('^第 ' + n + ' 处，' + state + '，', 'u'))
      await row.click()
      await list.waitFor({ state: 'hidden' })
    }

    await compare()
    await pick(reference)
    await reuse.check()
    assert.ok(!await expand.isVisible())
    await locate(100, '待核对')
    await marks('深', '浅')
    await keep.click()
    await marks('旧', '晴风过桥')
    await rewrite.click()
    await edit.getByRole('textbox', { name: '改写内容' }).fill(custom)
    await button('预览改写', edit).click()
    await button('确认改写', preview).click()
    await selection(a, changed, lf(changed).indexOf(custom), custom)
    await resume.click()
    await marks('红', '晴')

    await locate(100, '待核对')
    assert.ok(await reuse.isChecked() && await expand.isVisible())
    assert.match(await dialog.innerText(), /末段有 1 处保留标记/u)
    assert.match(await dialog.innerText(), /取消勾选会清除标记/u)
    for (const action of [keep, adopt, rewrite, button('恢复待核对', dialog)]) {
      assert.ok(!await action.isVisible() || await action.isDisabled(), 'the grouped tail must stay read-only')
    }
    if (optOut) await reuse.uncheck()
    await expand.click()
    await dialog.getByTestId('file-current-mark').filter({ hasText: /^暗$/u }).waitFor()
    await marks('暗', '亮')
    if (optOut) await reuse.check()
    await locate(101, optOut ? '待核对' : '已保留')
    await marks('深', '浅')
    if (!optOut) {
      await button('恢复待核对', dialog).click()
      await marks('深', '浅')
    }
    assert.ok(await keep.isEnabled() && !await button('查看已保留', dialog).isVisible())
    assert.ok(await button('下一处', dialog).isDisabled())
    const saved = await read()
    assert.equal(saved.revision, initial.revision + 1)
    assert.deepEqual(saved.chapters.map(c => [c.id, c.text]), [[a, changed], [b, second]])
    assert.equal(count('save_document'), 1)
    await isolated(1)
    console.log('PASS #101', optOut ? 'stays pending after opting out' : 'recovers the kept original and can be restored')
  }, { timeoutMs: 20000 })
}
