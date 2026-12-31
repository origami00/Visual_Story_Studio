// Alternate a rewrite and an adoption at the same place. A weak reference
// to each return button lets us detect a chain of retired review sessions.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const rounds = 16
const first = Array.from({ length: rounds / 2 + 1 }, (_, i) =>
  '第' + (i + 1) + '晚，雾灯闪了三下。渡口还系着旧船，船夫早已上岸。' + ['\r\n', '\n', '\r'][i % 3]).join('')
const second = '钟楼里的灯熄灭了。\r\n另一岸，渔火还亮着。\n'

await runStudio(async context => {
  const { page } = context
  const { a, b, initial, read, reopen, area, button, dialog, adopt, confirm, resume,
    compare, pick, marks, selection, count, isolated } = await adoptionFixture(context, first, second)
  const edit = page.getByRole('dialog', { name: '自行改写此处' })
  const review = page.getByRole('dialog', { name: '确认改写此处' })
  let current = first
  const saved = async n => {
    const work = await read()
    assert.equal(count('save_document'), n)
    assert.equal(work.revision, initial.revision + n)
    assert.deepEqual(work.chapters.map(c => [c.id, c.text]), [[a, current], [b, second]])
  }
  await compare()
  await pick(first.replaceAll('旧', '新') + second)
  await dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' }).check()
  await marks('旧', '新')
  for (let i = 1; i <= rounds; i++) {
    const rewrite = i % 2 === 1
    const [before, after] = rewrite ? ['旧', '纸'] : ['纸', '新']
    if (rewrite) {
      await button('自行改写', dialog).click()
      await edit.getByRole('textbox', { name: '改写内容' }).fill(after)
      await button('预览改写', edit).click()
      await button('确认改写', review).click()
    } else {
      await adopt.click()
      await confirm.click()
    }
    const start = lf(current).indexOf(before)
    current = current.replace(before, after)
    await selection(a, current, start, after)
    await resume.evaluate(el => { (window.returnButtons ??= []).push(new WeakRef(el)) })
    await resume.click()
    await marks(rewrite ? '纸' : '旧', '新')
    await saved(i)
  }

  // Collect before closing or reloading. Only weak references cross turns.
  // Allow the last two buttons to survive, including any reused element.
  const cdp = await page.context().newCDPSession(page)
  await cdp.send('HeapProfiler.collectGarbage')
  await cdp.send('HeapProfiler.collectGarbage')
  await cdp.detach()
  const retained = await page.evaluate(() => {
    const buttons = window.returnButtons.map(ref => ref.deref())
    const recent = new Set(buttons.slice(-2))
    return buttons.flatMap((el, i) => el && !recent.has(el) ? [i + 1] : [])
  })

  await button('关闭', dialog).click()
  await reopen()
  await saved(rounds)
  assert.equal(await area.inputValue(), lf(current))
  await isolated(1)
  console.log('Checked', rounds, 'saved edits and one clean reopen. Earlier buttons still live at rounds', retained)
  assert.deepEqual(retained, [])
}, { timeoutMs: 20000 })
