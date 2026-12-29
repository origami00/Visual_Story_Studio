// Chromium supplies the real dialog, keyboard defaults and form submission.
// Simulate only the IME signals unavailable on a headless Linux worker.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'

let holdFailure
await runStudio(async ({ page, request, open }) => {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const seed = await request('test_search_seed', { projectId })
  assert.equal(seed.error, undefined)
  await open()
  const cdp = await page.context().newCDPSession(page)
  const button = name => page.getByRole('button', { name, exact: true })
  const query = page.getByLabel('查找文字', { exact: true })
  const first = page.getByRole('list', { name: '搜索结果' }).getByRole('button').first()
  const calls = () => page.evaluate(() => window.synthetic.calls.filter(name => name.startsWith('project_search')))
  const focused = element => element.and(page.locator(':focus')).waitFor()

  for (const [name, term, kind, action] of [
    ['项目搜索与引用', '检索灯塔', 'text', '打开准确命中'],
    ['跨作品与世界关系检索', '检索设定源', 'world', '打开关系目标'],
  ]) {
    await button('视图').click()
    await page.getByRole('menuitem', { name, exact: true }).click()
    const dialog = page.getByRole('dialog', { name, exact: true })
    await query.fill(term)
    await page.getByLabel('类型', { exact: true }).selectOption(kind)
    await query.press('Enter')
    await first.waitFor()
    const before = await calls()

    // Some WebViews omit the marker on keys inside compositionstart/end.
    await query.dispatchEvent('compositionstart')
    await page.keyboard.press('ArrowDown')
    assert.ok(await query.evaluate(el => el === document.activeElement), 'candidate arrow must stay in the input')
    await page.keyboard.press('Enter')
    await query.evaluate(el => el.form.requestSubmit())
    await button('搜索').click()
    await first.click()
    await button('关闭搜索').click()
    await page.keyboard.press('Escape')
    await dialog.dispatchEvent('cancel', { cancelable: true })
    await focused(query)
    assert.deepEqual(await calls(), before)
    await query.dispatchEvent('compositionend')

    // Others dispatch the last marked key after compositionend. Exercise
    // each signal independently, including the cancel/submit fallbacks.
    for (const signal of [{ isComposing: true }, { keyCode: 229 }]) {
      const result = await query.evaluate((input, marker) => {
        const init = { bubbles: true, cancelable: true }
        const key = (key, code = key) => input.dispatchEvent(new KeyboardEvent('keydown', { ...init, key, code, ...marker }))
        const fire = (target, name) => target.dispatchEvent(Object.assign(new Event(name, init), marker))
        key('ArrowDown')
        return {
          focused: input === document.activeElement,
          enter: key('Enter'), escape: key('Escape'), process: key('Process', 'NumpadEnter'),
          submit: fire(input.form, 'submit'), cancel: fire(input.closest('dialog'), 'cancel'),
        }
      }, signal)
      assert.deepEqual(result, { focused: true, enter: false, escape: false, process: false, submit: false, cancel: false })
      assert.equal(await dialog.count(), 1)
      assert.deepEqual(await calls(), before)
    }

    // No delayed guard should swallow the first normal key after commitment.
    await page.keyboard.press('ArrowDown')
    await focused(first)
    await page.keyboard.press('Enter')
    await focused(button(action))
    const searches = async () => (await calls()).filter(name => name === 'project_search').length
    const prior = before.filter(name => name === 'project_search').length
    for (const key of ['Escape', 'Enter']) {
      await query.fill('')
      await cdp.send('Input.imeSetComposition', { text: '临时', selectionStart: 2, selectionEnd: 2 })
      await page.keyboard.press(key)
      assert.equal(await dialog.count(), 1)
      assert.equal(await searches(), prior)
      await cdp.send('Input.insertText', { text: term })
      assert.equal(await query.inputValue(), term)
    }
    await query.press('Enter')
    await first.waitFor()
    assert.equal(await searches(), prior + 1)

    if (kind === 'text') {
      // In-flight buttons become disabled. A stale native reply should rescue
      // lost focus, while leaving an author's newly chosen control alone.
      assert.equal((await request('test_search_change', {
        projectId, documentId: seed.value.targetDocumentId,
      })).error, undefined)
      const scope = page.getByLabel('作品', { exact: true })
      for (const mode of ['immediate', 'blurred', 'moved']) {
        holdFailure = mode === 'immediate' ? undefined : Promise.withResolvers()
        try {
          await query.press('ArrowDown')
          await focused(first)
          await page.keyboard.press('Enter')
          if (holdFailure) {
            await dialog.locator('ol[aria-busy=true]').waitFor()
            if (mode === 'moved') await scope.focus()
            else await page.waitForFunction(() => document.activeElement === document.body)
          }
        } finally { holdFailure?.resolve() }
        await dialog.getByRole('alert').filter({ hasText: '内容已变化' }).waitFor()
        // An immediate failure before the button disables may keep its focus.
        if (mode === 'immediate') await focused(query.or(first))
        else await focused(mode === 'moved' ? scope : query)
      }
    }
    await page.keyboard.press('Escape')
    await dialog.waitFor({ state: 'detached' })
    console.log('PASS', name, 'IME candidate selection, guarded submission, navigation and dismissal')
  }
}, {
  timeoutMs: 20000,
  expectedError: (command, error) => command === 'project_search_resolve' && error === 'SEARCH_STALE',
  async afterReply(command, data) {
    if (command === 'project_search_resolve' && data.error === 'SEARCH_STALE') await holdFailure?.promise
  },
})
