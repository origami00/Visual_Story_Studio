import assert from 'node:assert/strict'

// The caller owns an open disposable project. Exercise the same controls in
// WebView2 and Chromium, with no dependency on a project path or test bridge.
export async function prepareEditorialManuscript(page, chapters) {
  const field = page.getByRole('textbox', {name:'正文', exact:true})
  const directory = page.getByRole('tabpanel', {name:'章节', exact:true})
  const rows = directory.locator('button[data-chapter-id]')
  const saved = page.getByRole('button', {name:'立即保存', exact:true}).and(page.locator('.save-state.clean'))
  const items = []

  async function check(item, text = item.text) {
    await page.waitForFunction(id => {
      const area = document.activeElement
      return area?.getAttribute('aria-label') === '正文' && area.dataset.document === id && !area.readOnly
    }, item.id)
    await saved.waitFor()
    assert.equal(await field.inputValue(), text)
    assert.deepEqual(await rows.evaluateAll(buttons => buttons.map(b => [
      b.dataset.chapterId, b.getAttribute('aria-label'), b.getAttribute('aria-pressed'),
    ])), items.map(ch => [ch.id, ch.title, String(ch.id === item.id)]))
  }

  await field.waitFor()
  await saved.waitFor()
  assert.equal(await rows.count(), 1, 'Start with the single chapter of a fresh test manuscript')
  const first = await field.getAttribute('data-document')
  assert.ok(first)
  assert.equal(await rows.first().getAttribute('data-chapter-id'), first)
  const initial = await field.inputValue()
  for (const [i, [title, text]] of chapters.entries()) {
    if (i === 0) await field.press('F2')
    else await directory.getByRole('button', {name:'新建章节', exact:true}).click()
    const dialog = page.getByRole('dialog', {name:i === 0 ? '重命名章节' : '新建章节', exact:true})
    await dialog.getByRole('textbox', {name:'章节名称', exact:true}).fill(title)
    await dialog.getByRole('button', {name:i === 0 ? '保存名称' : '创建章节', exact:true}).click()
    await dialog.waitFor({state:'detached'})
    const id = await rows.nth(i).getAttribute('data-chapter-id')
    assert.ok(id && !items.some(ch => ch.id === id), 'Each chapter needs its own item ID')
    if (i === 0) assert.equal(id, first, 'Renaming must retain the original chapter')
    const item = {id, title, text}
    items.push(item)
    await check(item, i === 0 ? initial : '')
    await field.fill(text)
    await field.press('Control+s')
    await check(item)
  }

  // Revisit both namesakes independently before returning to the first.
  for (const item of [...items.slice(1), items[0]]) {
    await directory.locator('button[data-chapter-id="' + item.id + '"]').click()
    await check(item)
  }
  return items
}
