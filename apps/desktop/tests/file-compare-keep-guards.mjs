// P0-06-KEEP-ORIGINAL-TRIAL. A kept passage stops being reviewed when
// its text changes. Never disclose the rejected suggestion to the project.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const first = '三声雾笛。\r\n木船已经驶出海湾，船舱里还有一只旧钟。\n'
const second = '钟楼里的灯熄灭了。\r夕阳落在了窗台上。\n'
const revised = first.replace('三', '九')
const privateText = '未寄出的密信'
const reference = first.replace('三', '四').replace('旧', '新') + second.replace('窗台', privateText)

await runStudio(async context => {
  const { page } = context
  const { a, b, initial, button, dialog, read, pick, compare, marks, selection, resume,
    isolated, count } = await adoptionFixture(context, first, second)
  const reuse = dialog.getByRole('checkbox', { name: '继续对照时沿用此稿' })
  const keep = button('保留原文', dialog)
  const kept = button('查看已保留', dialog)
  const edit = button('回正文修改', dialog)
  const privateCheck = async picks => {
    await isolated(picks)
    const evidence = await page.evaluate(() => JSON.stringify([localStorage, sessionStorage, window.outgoing]))
    for (const token of [privateText, '潮痕.txt']) assert.ok(!evidence.includes(token))
  }
  await page.evaluate(() => {
    const send = window.testCommand
    window.outgoing = []
    window.testCommand = (cmd, args) => {
      window.outgoing.push(JSON.stringify(args))
      return send(cmd, args)
    }
  })

  await compare()
  await pick(reference)
  await reuse.check()
  await marks('三', '四')
  await keep.evaluate(el => {
    el.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    el.click()
    el.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }))
  })
  await marks('三', '四')
  await keep.click()
  await marks('旧', '新')
  await page.keyboard.press('F7')
  await marks('窗台', privateText)
  await keep.click()
  await marks('旧', '新')
  await privateCheck(1)

  // While editing the only pending change, revise an earlier kept passage.
  await edit.click()
  await selection(a, first, lf(first).indexOf('旧'), '旧')
  await page.keyboard.press('Control+Home')
  await page.keyboard.press('Shift+ArrowRight')
  await page.keyboard.insertText('九')
  await resume.click()
  await marks('旧', '新')
  await page.keyboard.press('Shift+F7')
  await marks('九', '四')
  await kept.click()
  await marks('窗台', privateText)
  assert.ok(await button('上一处', dialog).isDisabled() && await button('下一处', dialog).isDisabled())
  await button('查看待核对', dialog).click()
  await pick(null)
  assert.ok(await reuse.isChecked())
  await kept.click()
  await marks('窗台', privateText)
  await privateCheck(2)
  const saved = await read()
  assert.equal(saved.revision, initial.revision + 1)
  assert.deepEqual(saved.chapters.map(c => c.text), [revised, second])
  console.log('PASS IME does not keep text, manual edits invalidate only the affected decision, cancelled selection keeps the rest')

  // Explicit opt-out and even a fresh pick of the same file start over.
  const fresh = async () => {
    await reuse.check()
    await page.keyboard.press('Shift+F7')
    await page.keyboard.press('Shift+F7')
    await marks('九', '四')
    await page.keyboard.press('F7')
    await marks('旧', '新')
    await page.keyboard.press('F7')
    await marks('窗台', privateText)
  }
  await reuse.uncheck()
  await fresh()
  await keep.click()
  await pick(reference)
  assert.ok(!await reuse.isChecked())
  await fresh()
  await keep.click()
  await marks('九', '四')
  await edit.click()
  await selection(a, revised, 0, '九')
  await button('结束对照').click()
  assert.equal(await resume.count(), 0)
  await compare()
  await pick(reference)
  await fresh()
  await keep.click()
  await edit.click()
  await selection(a, revised, 0, '九')
  await button('下一章').click()
  await page.waitForFunction(id => document.querySelector('textarea.prose')?.dataset.document === id, b)
  assert.equal(await resume.count(), 0)
  await privateCheck(4)
  console.log('PASS clearing reuse, replacing the file, ending review and switching chapters retire kept decisions')

  await compare()
  await pick(reference)
  await fresh()
  // Clipped and cross-chapter spans cannot be silently marked as reviewed.
  const whole = revised + second
  for (const text of [whole.replace('九', '四'.repeat(145)), whole.replace('钟。\n钟楼', '一')]) {
    await pick(text)
    await reuse.check()
    assert.ok(!await keep.isVisible() || await keep.isDisabled())
    assert.ok(await edit.isEnabled())
  }
  await button('关闭', dialog).click()
  await dialog.waitFor({ state: 'hidden' })
  assert.deepEqual(await read(), saved)
  assert.equal(count('save_document'), 1)
  await privateCheck(7)
  console.log('PASS clipped and cross-chapter changes remain pending, kept file content stays out of storage and commands')
}, { timeoutMs: 15000 })
