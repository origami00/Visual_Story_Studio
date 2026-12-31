// P0-06-COMPARE-EXPAND-TRIAL. The first chapter ends in a single
// regional indicator. CD can be a whole flag in the combined manuscript
// but no longer a whole flag when the second chapter is read on its own.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture } from './file-adoption-fixture.mjs'

const flags = letters => Array.from(letters, c => String.fromCodePoint(0x1f1e6 + c.charCodeAt(0) - 65)).join('')
const prefix = '暗。'.repeat(97) + '边城来信，'
const suffix = '。远处的帆船暗了。'
const first = prefix + flags('A')
const second = '河' + flags('MNCD') + suffix
const reference = prefix.replaceAll('暗', '明') + flags('ABGHIJKLMNEF') + suffix.replace('暗', '明')
const inserted = flags('BBCIJNP')
const changed = second.replace('河', inserted)

await runStudio(async context => {
  const { page } = context
  const { a, b, initial, read, button, area, dialog, adopt, resume, compare, pick, marks,
    selection, count, isolated } = await adoptionFixture(context, first, second)
  const list = page.getByRole('dialog', { name: '差异目录' })
  const search = list.getByRole('searchbox', { name: '查找差异' })
  const open = button('差异目录', dialog)
  const keep = button('保留原文', dialog)
  await compare()
  await pick(reference)
  await dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' }).check()
  await open.click()
  await search.fill('#99')
  await search.press('Enter')
  await marks(flags('CD'), flags('EF'))
  await keep.click()
  await marks('暗', '明')
  await button('回正文修改', dialog).click()
  await selection(b, second, second.indexOf('暗'), '暗')

  // Change only the prefix. CD, its suggestion, chapter and external
  // offset all survive. The preceding N now pairs with C in this chapter.
  await area.evaluate(el => el.setSelectionRange(0, 1))
  await page.keyboard.insertText(inserted)
  assert.equal(await area.inputValue(), changed)
  await area.press('Control+s')
  await page.locator('.save-state.clean').waitFor()
  await resume.click()
  await button('展开后续', dialog).click()
  await open.click()
  await search.fill('#100')
  const row = list.getByRole('button', { name: /^第 100 处，/u })
  assert.match(await row.getAttribute('aria-label'), /^第 100 处，待核对，/u)
  await button('待核对', list).click()
  await row.click()
  await marks(flags('CD'), flags('EF'))
  for (const action of [keep, adopt, button('自行改写', dialog), button('恢复待核对', dialog)]) {
    assert.ok(!await action.isVisible() || await action.isDisabled(), 'a split flag must remain read-only')
  }
  await page.keyboard.press('F7')
  await marks('暗', '明')
  assert.ok(await keep.isEnabled() && await adopt.isEnabled())
  const saved = await read()
  assert.equal(saved.revision, initial.revision + 1)
  assert.deepEqual(saved.chapters.map(c => [c.id, c.text]), [[a, first], [b, changed]])
  assert.equal(count('save_document'), 1)
  await isolated(1)
  console.log('PASS the chapter-local split flag stays pending after expansion and only the prefix edit reaches disk')
}, { timeoutMs: 25000 })
