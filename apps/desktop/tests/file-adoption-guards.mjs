// P0-06-APPLY-CHANGE-TRIAL. Unsafe comparisons remain available for manual
// editing. A pending adoption must never replace a newer save or draft.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture, lf } from './file-adoption-fixture.mjs'

const passages = Array.from({ length: 101 }, (_, i) => '渡口 ' + (i + 1) + '，潮水退了。请确认旧稿。\n')
const first = '雾灯闪了三下。\r\n' + passages.join('') + '潮声未歇，船已离港。'
const second = '远处的书箱。钟楼里的灯熄灭了。\n'
const whole = first + second
const replacement = first.replace('三', '四')
let failing = false

await runStudio(async context => {
  const { page } = context
  const { a, b, initial, call, read, write, reopen, button, area, dialog, prompt, adopt, confirm, resume,
    compare, pick, marks, selection, count, isolated } = await adoptionFixture(context, first, second)
  const close = async () => {
    await button('关闭', dialog).click()
    await dialog.waitFor({ state: 'hidden' })
  }
  const manualOnly = async () => {
    assert.ok(!await adopt.isVisible() || await adopt.isDisabled())
    assert.ok(await button('回正文修改', dialog).isEnabled())
    await close()
  }
  await compare()
  await pick(whole.replace('港。远', '晖'))
  await marks('港。远', '晖')
  await manualOnly()
  await compare()
  await pick(first + '插入' + second)
  await marks('', '插入')
  await manualOnly()
  await compare()
  await pick(whole.replace('三', '四'.repeat(145)))
  assert.equal(await dialog.getByTestId('file-other-mark').textContent(), '四'.repeat(144))
  await manualOnly()
  // At the preview limit the last glyph is still available by keyboard.
  // The whole dialog stays on screen, even when the marked excerpt scrolls.
  const viewport = page.viewportSize()
  await page.setViewportSize({ width: 750, height: 510 })
  await compare()
  await pick(whole.replace('三', '四'.repeat(144)))
  await adopt.click()
  const afterText = prompt.getByRole('region', { name: '采纳后正文' })
  await afterText.waitFor()
  assert.equal(await afterText.locator('mark').textContent(), '四'.repeat(144))
  await prompt.getByText('144 个字符', { exact: true }).waitFor()
  if (await afterText.evaluate(el => el.querySelector('mark').getBoundingClientRect().bottom > el.getBoundingClientRect().bottom + 1)) {
    await prompt.getByText(/下方还有改动/u).waitFor()
    await afterText.press('End')
    await page.waitForFunction(() => {
      const el = document.activeElement
      return el?.getAttribute('aria-label') === '采纳后正文' && el.scrollTop > 0 &&
        el.scrollTop + el.clientHeight >= el.scrollHeight - 1
    })
    await prompt.getByText(/上方还有改动/u).waitFor()
  }
  const action = await confirm.boundingBox()
  assert.ok(action && action.y + action.height <= 510)
  await button('取消', prompt).click()
  await close()
  await page.setViewportSize(viewport)
  await compare()
  await pick(whole.replaceAll('退', '涨'))
  await dialog.getByText(/第 100 处合并/u).waitFor()
  for (let i = 1; i < 100; i++) await page.keyboard.press('F7')
  // The grouped tail is short enough to display, but includes matching words.
  await marks('退了。请确认旧稿。\n渡口 101，潮水退', '涨了。请确认旧稿。\n渡口 101，潮水涨')
  await manualOnly()
  assert.deepEqual(await read(), initial)
  assert.equal(count('save_document'), 0)
  console.log('PASS cross-chapter span, ambiguous insertion, clipped preview and grouped changes require manual editing')

  await compare()
  await pick(replacement + second)
  await marks('三', '四')
  assert.equal(await adopt.count(), 1, 'a single safe change must offer adoption')
  const composingClick = control => control.evaluate(el => {
    el.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    el.click()
    el.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }))
  })
  await composingClick(adopt)
  assert.ok(!await prompt.isVisible())
  await adopt.click()
  await confirm.waitFor()
  const before = count('refresh_project')
  await composingClick(confirm)
  assert.ok(await prompt.isVisible())
  assert.equal(count('refresh_project'), before)

  // Lose a reply after the real database read. Repeated input during this
  // read must neither commit a second adoption nor dismiss the pending one.
  await page.evaluate(() => {
    const send = window.testCommand
    window.testCommand = async (cmd, args) => {
      const reply = await send(cmd, args)
      if (cmd !== 'refresh_project') return reply
      window.testCommand = send
      return new Promise(done => { window.failRead = () => done({ error: 'PROJECT_BUSY' }) })
    }
  })
  await confirm.click()
  await page.waitForFunction(() => !!window.failRead)
  await confirm.evaluate(el => el.click())
  await page.keyboard.press('Escape')
  assert.ok(await prompt.isVisible())
  assert.equal(count('refresh_project'), before + 1)
  await page.evaluate(() => window.failRead())
  await prompt.getByRole('alert').waitFor()
  assert.ok(await confirm.isEnabled())
  assert.equal(await area.inputValue(), lf(first))
  assert.deepEqual(await read(), initial)
  assert.equal(count('save_document'), 0)
  console.log('PASS IME, duplicate activation, Escape and failed read leave the original manuscript intact')

  // Abort the SQLite transaction at its receipt. The editor keeps the new
  // draft while durable text stays unchanged until an explicit retry.
  await call('test_save_fault', { enabled: true })
  failing = true
  await confirm.click()
  await selection(a, replacement, lf(replacement).indexOf('四'), '四')
  await resume.click()
  await page.locator('.save-state.error').waitFor()
  assert.ok(!await dialog.isVisible())
  assert.equal(await area.inputValue(), lf(replacement))
  assert.deepEqual(await read(), initial)
  await isolated(6)
  await call('test_save_fault', { enabled: false })
  failing = false
  await compare(true)
  await pick(replacement + second, 'match')
  await close()
  const saved = await read()
  assert.equal(saved.revision, initial.revision + 1)
  assert.deepEqual(saved.chapters.map(c => c.text), [replacement, second])
  console.log('PASS real SQLite rollback, unsaved draft retained, one durable revision after retry and recheck')

  const preview = async external => {
    await compare()
    await pick(external)
    await marks('四', '五')
    await adopt.click()
    await confirm.waitFor()
  }
  const reject = async () => {
    const attempts = count('save_document')
    await confirm.click()
    await prompt.getByRole('alert').waitFor()
    assert.ok(await confirm.isEnabled())
    await button('取消', prompt).click()
    await close()
    assert.equal(count('save_document'), attempts)
    assert.equal(await area.inputValue(), lf(replacement))
  }
  const next = replacement.replace('四', '五')
  await preview(next + second)
  const concurrent = second + '另一处保存。'
  await write(b, concurrent, saved.revision)
  await reject()
  const updated = await read()
  assert.equal(updated.revision, saved.revision + 1)
  assert.deepEqual(updated.chapters.map(c => c.text), [replacement, concurrent])
  await reopen()
  await preview(next + concurrent)
  const pending = '还未恢复的草稿。'
  await write(b, pending, updated.revision, 'stage_checkpoint')
  await reject()
  assert.deepEqual(await read(), updated)
  const staged = await call('refresh_project')
  assert.deepEqual(staged.drafts.map(c => [c.chapterId, c.text]), [[b, pending]])
  await isolated(9)
  await reopen()
  await page.getByTestId('recovery-dialog').waitFor()
  assert.deepEqual((await call('refresh_project')).drafts, staged.drafts)
  assert.equal(count('resolve_draft'), 0)
  console.log('PASS concurrent save and unresolved draft in another chapter block adoption and survive reopen')
}, { timeoutMs: 15000, expectedError: (cmd, code) => failing && cmd === 'save_document' && code === 'MIGRATION_SQL_FAILED' })
