import assert from 'node:assert/strict'

export async function exerciseGuards(page, pass) {
  const button = name => page.getByRole('button', { name, exact: true })
  const field = key => page.locator('textarea[data-sp-key="' + key + '"]')
  const signals = () => page.evaluate(() => window.screenplayFixture.signals())
  const idle = () => page.waitForFunction(() => !window.screenplayFixture.signals().guard.busy)
  await page.evaluate(() => window.screenplayFixture.guards())
  await page.waitForFunction(() => window.screenplayFixture.signals().guard?.revision > 0)
  const rain = field('rain')
  const original = await rain.inputValue()
  await rain.focus()
  await button('删除段落').click()
  await button('确认删除').waitFor()
  await field('paper').focus()
  await button('确认删除').waitFor({ state: 'detached' })
  assert.equal(await rain.inputValue(), original)
  assert.equal(await field('paper').inputValue(), '她把船票按在窗口。')
  pass('Changing the focused paragraph invalidates a stale delete prompt')

  await rain.focus()
  // Change the clock only for this synchronous sequence so the second input
  // exceeds the ordinary 850 ms coalescing interval without a timing race.
  await rain.evaluate(area => {
    const now = Date.now
    const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
    const input = value => {
      set.call(area, value)
      area.dispatchEvent(new InputEvent('input', { bubbles: true, data: value,
        inputType: 'insertCompositionText', isComposing: true }))
    }
    try {
      area.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
      input('ni')
      Date.now = () => now() + 1500
      input('你')
      area.dispatchEvent(new CompositionEvent('compositionend', { data: '你', bubbles: true }))
    } finally { Date.now = now }
  })
  assert.equal(await rain.inputValue(), '你')
  await rain.press('Control+z')
  assert.equal(await rain.inputValue(), original)
  assert.equal((await signals()).guard.dirty, false)
  pass('A slow Chinese composition undoes in one step without exposing the intermediate spelling')

  const holdClose = async text => {
    await rain.fill(text)
    await page.evaluate(() => window.screenplayFixture.pause())
    await button('关闭剧本').click()
    await button('保存并关闭').click()
    await page.waitForFunction(() => window.screenplayFixture.signals().guard.busy)
  }
  await holdClose('暂缓关闭')
  await button('取消').click()
  await page.evaluate(() => window.screenplayFixture.resume())
  await idle()
  assert.equal((await signals()).closeCount, 0)
  await holdClose('还在输入')
  await rain.focus()
  await rain.evaluate(el => el.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true })))
  await page.evaluate(() => window.screenplayFixture.resume())
  await idle()
  assert.equal((await signals()).closeCount, 0)
  assert.equal((await signals()).guard.composing, true)
  await rain.evaluate(el => el.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true })))
  await holdClose('先保存这一句')
  await rain.fill('等待期间又敲了一句。')
  await page.evaluate(() => window.screenplayFixture.resume())
  await idle()
  assert.equal((await signals()).closeCount, 0)
  assert.equal((await signals()).guard.dirty, true)
  assert.equal(await rain.inputValue(), '等待期间又敲了一句。')
  await button('关闭剧本').click()
  await button('保存并关闭').click()
  await page.waitForFunction(() => window.screenplayFixture.signals().closeCount === 1)
  assert.equal((await signals()).guard.dirty, false)
  pass('Cancel, IME and late edits prevent unintended close; the next explicit save and close succeeds once')

  await rain.fill('留在原作品里的草稿')
  await page.evaluate(() => window.screenplayFixture.changeProject())
  await page.getByRole('alert').filter({ hasText: '宿主已切换作品' }).waitFor()
  assert.equal(await button('保存剧本').isDisabled(), true)
  assert.equal(await rain.inputValue(), '留在原作品里的草稿')
  await button('导出 Fountain').click()
  await page.getByRole('dialog').waitFor()
  assert.equal(await button('另存新文件').count(), 0)
  await button('关闭').click()
  assert.equal((await signals()).fileCount, 0)
  assert.equal((await signals()).guard.dirty, true)
  pass('An in-place project change cannot retarget the saved draft or its file adapter')

  const long = await page.evaluate(() => window.screenplayFixture.longPassages())
  await field('cjk').waitFor()
  assert.ok(await page.locator('textarea[data-sp-key]').count() <= 96)
  const nav = page.getByLabel('筛选场号、场景或人物')
  await nav.fill('远岸')
  await nav.press('Enter')
  await page.waitForFunction(() => document.activeElement?.dataset.spKey === 'last')
  assert.equal(await field('last').inputValue(), '远岸')
  await button('打印预览').click()
  const print = page.locator('section[aria-label="剧本 A4 打印预览"]')
  await print.locator('article').first().waitFor()
  for (const line of long) {
    const parts = await print.locator('[data-proof-key="' + line.key + '"]').allTextContents()
    assert.ok(parts.length >= 2, 'Expected multiple pages for ' + line.key)
    assert.equal(parts.join(''), line.text)
  }
  const bad = await print.locator('article').evaluateAll(nodes => nodes.flatMap((n, i) =>
    n.scrollWidth > n.clientWidth + 1 || n.scrollHeight > n.clientHeight + 1 ||
    Math.abs(n.offsetHeight - 297 * 96 / 25.4) > 2 ? [{ page: i + 1, height: n.offsetHeight, width: n.scrollWidth }] : []))
  assert.deepEqual(bad, [])
  pass('Bounded edit rows and lossless A4 seams for 4,000 Chinese characters, 5,000 unbroken Latin letters and CRLF clusters')
}
