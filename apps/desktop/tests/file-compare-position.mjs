// P0-06-COMPARE-SESSION. Never carry an editor offset or a difference number
// into a new comparison. The external text is the sole stable coordinate.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const first = '钟声响了三次。\r\n月光照在空旷的码头上。\r\n这封旧信仍旧放在原来的地方。\r\n'
const second = '山路的尽头是一座红色的灯塔。\r天亮之前我们就能抵达。\n'
const revised = first.replace('三', '四').replace('旧信', '信')
const edited = second.replace('红', '蓝')

await runStudio(async context => {
  const { page } = context
  const { a, b, button, dialog, adopt, confirm, resume, compare, pick, marks, selection, read, isolated } =
    await adoptionFixture(context, first, second)
  const again = async (from, to) => {
    await resume.click()
    await marks(from, to)
    await isolated(1)
  }
  const apply = async () => {
    await adopt.click()
    await confirm.click()
  }

  await compare()
  await pick(revised + edited)
  await dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' }).check()
  await page.keyboard.press('F7')
  await marks('旧', '')
  await button('回正文修改', dialog).click()
  await selection(a, first, lf(first).indexOf('旧信'), '旧')

  // Add a new earlier difference. The deletion moves from 2/3 to 3/4.
  const prefix = '𠮷野的日记。'
  await page.keyboard.press('Control+Home')
  await page.keyboard.insertText(prefix)
  const expanded = prefix + first
  await again('旧', '')
  await apply()
  const shortened = expanded.replace('旧信', '信')
  await selection(a, shortened, lf(shortened).indexOf('信'), '')
  await button('撤销采纳').click()
  await button('重做采纳').waitFor()
  await again('旧', '')
  assert.equal((await read()).chapters[0].text, expanded)
  console.log('PASS an earlier insertion and an undone deletion return to the same external gap')

  await apply()
  await again('红', '蓝')
  assert.ok(await button('下一处', dialog).isDisabled())
  await apply()
  await selection(b, edited, edited.indexOf('蓝'), '蓝')
  await again(prefix, '')
  assert.ok(await button('上一处', dialog).isDisabled())
  assert.deepEqual((await read()).chapters.map(c => c.text), [shortened, edited])
  console.log('PASS resolved gaps advance across chapters and wrap to the first remaining change')
}, { timeoutMs: 15000 })
