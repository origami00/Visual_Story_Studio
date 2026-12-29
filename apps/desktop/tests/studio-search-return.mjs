// Run against a disposable project. The same word occurs twice on purpose:
// returning to the author's selection must never mean searching for it again.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

let faulty = false
await runStudio(async ({ page, request, commands, open }) => {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const call = async (command, args = {}) => {
    const reply = await request(command, { projectId, ...args })
    assert.equal(reply.error, undefined, command + ' ' + reply.error)
    return reply.value
  }
  const target = await call('test_search_seed')
  const field = page.getByRole('textbox', { name: '正文', exact: true })
  const chapterId = await field.getAttribute('data-document')
  const read = async id => (await call('refresh_project')).works.find(w => w.documentId === id)
  const source = (await call('refresh_project')).works.find(w => w.chapters.some(c => c.id === chapterId))
  assert.notEqual(source.documentId, target.targetDocumentId)
  const button = name => page.getByRole('button', { name, exact: true })
  const menu = async name => {
    await button('视图').click()
    await page.getByRole('menuitem', { name, exact: true }).click()
  }
  const settle = async () => page.evaluate(() => new Promise(done =>
    requestAnimationFrame(() => requestAnimationFrame(() => done()))))
  const select = async (start, end, top) => {
    await field.evaluate((area, { start, end, top }) => {
      area.focus()
      area.setSelectionRange(start, end, 'backward')
      area.scrollTop = top
      area.dispatchEvent(new Event('select', { bubbles: true }))
    }, { start, end, top })
    await settle()
  }
  const position = async () => field.evaluate(area => ({
    chapter: area.dataset.document, start: area.selectionStart, end: area.selectionEnd,
    direction: area.selectionDirection, top: area.scrollTop, focused: document.activeElement === area,
  }))
  const search = async text => {
    await menu('项目搜索与引用')
    await page.getByLabel('查找文字', { exact: true }).fill(text)
    await page.getByLabel('类型', { exact: true }).selectOption('text')
    await button('搜索').click()
    await page.getByRole('list', { name: '搜索结果' }).getByRole('button').click()
    await button('打开准确命中').click()
    await page.waitForFunction(text => {
      const area = document.querySelector('textarea.prose')
      return document.activeElement === area && area.value.slice(area.selectionStart, area.selectionEnd) === text
    }, text)
    await settle()
  }
  const back = async () => {
    await menu('返回搜索前文档')
    await page.waitForFunction(() => {
      const area = document.querySelector('textarea.prose')
      return area && area === document.activeElement && !area.readOnly
    })
    await settle()
  }
  const repeat = '风向🌙𠮷'
  const draft = '港口信号。' + repeat + '\n' + '海鸟和帆船。\n'.repeat(180) + repeat + '在这里。\n' + '继续航行。\n'.repeat(42)
  const story = draft + '未离开原章。'
  await field.fill(draft)
  await field.press('Control+End')
  await page.keyboard.insertText('未离开原章。')
  const start = story.lastIndexOf(repeat)
  const top = await field.evaluate(area => parseFloat(getComputedStyle(area).lineHeight) * 178)
  await select(start, start + repeat.length, top)
  const before = await position()
  assert.ok(before.top > 0)
  await search('港口信号')
  assert.equal((await position()).start, 0)
  const saved = commands.filter(c => c === 'save_document').length
  await back()
  assert.deepEqual(await position(), before, 'recover the exact selection, direction and scroll in the same chapter')
  assert.equal(commands.filter(c => c === 'save_document').length, saved)
  assert.equal(await field.inputValue(), story)

  // A second visit through a fresh snapshot still resolves to the same
  // chapter and author selection, including via the dialog's native link.
  await menu('继续上次搜索')
  const hit = page.getByRole('list', { name: '搜索结果' }).getByRole('button')
  await hit.and(page.locator(':focus')).waitFor()
  await button('打开准确命中').click()
  await page.waitForFunction(() => document.querySelector('textarea.prose')?.selectionStart === 0)
  await menu('继续上次搜索')
  await hit.and(page.locator(':focus')).waitFor()
  await button('返回搜索前的文档').click()
  await page.locator('dialog.studio-search-dialog').waitFor({ state: 'detached' })
  await settle()
  assert.deepEqual(await position(), before)
  assert.ok(commands.includes('project_search_return'))
  // The two navigations only moved the selection. Ctrl+Z must still undo
  // the author's edit, not a synthetic write or the search itself.
  await field.press('Control+z')
  assert.equal(await field.inputValue(), draft, 'same-chapter navigation must preserve local undo')
  await field.press('Control+y')
  assert.equal(await field.inputValue(), story)

  // Switching a document after a failed save must leave both input and origin intact.
  await select(story.length, story.length, Number.MAX_SAFE_INTEGER)
  const caret = await position()
  await search('合成检索灯塔')
  assert.equal((await position()).chapter, target.targetChapterId)
  const readTarget = async () => (await read(target.targetDocumentId)).chapters.find(c => c.id === target.targetChapterId).text
  const original = await readTarget()
  assert.ok(original.includes('\r\n') && /[^\r]\n/.test(original), 'exercise both CRLF and LF in the saved chapter')
  faulty = true
  await call('test_search_fault', { enabled: true })
  const changed = (await field.inputValue()) + '\n命中处的新稿'
  // Append at the actual caret. fill() selects the whole chapter, making
  // its mixed line endings part of the replacement instead of untouched text.
  await field.press('Control+End')
  await field.press('Enter')
  await page.keyboard.insertText('命中处的新稿')
  await menu('返回搜索前文档')
  await page.getByRole('alert').first().waitFor()
  assert.equal(await field.inputValue(), changed)
  assert.equal((await position()).chapter, target.targetChapterId)
  assert.equal(await readTarget(), original)
  await call('test_search_fault', { enabled: false })
  faulty = false
  await back()
  assert.deepEqual(await position(), caret, 'the end-of-document caret survives a retry')
  // The native body retains the old mixed line endings and the first
  // separator is used for the inserted newline in this fixture.
  assert.equal(await readTarget(), original + '\r\n命中处的新稿')

  // A different complete text must not inherit an offset, even at the same
  // length with exactly the same selected substring at the old coordinates.
  await select(start, start + repeat.length, top)
  await search('命中处的新稿')
  const replacement = story.replace('港口信号', '山顶灯光')
  await call('save_document', { request: { projectId, documentId: source.documentId, chapterId,
    expectedRevision: (await read(source.documentId)).revision, commandId: randomUUID(), text: replacement } })
  await back()
  assert.equal(await field.inputValue(), replacement)
  const stale = await position()
  assert.equal(stale.start, stale.end)
  assert.equal(stale.start, 0)
  await page.getByText(/原章正文已变化/).first().waitFor()

  await open()
  assert.equal(await field.inputValue(), replacement)
  await button('视图').click()
  for (const name of ['继续上次搜索', '返回搜索前文档']) {
    assert.ok(await page.getByRole('menuitem', { name, exact: true }).isDisabled())
  }
  await page.keyboard.press('Escape')

  // A revision change elsewhere in the work must not cost the author
  // their place. Also make the window narrow enough to rewrap long lines.
  const lines = ('沿着码头往北走，越过雾中的栈桥。'.repeat(8) + '\n').repeat(24)
  const long = lines + repeat + '\n' + '潮声。\n'.repeat(34)
  await field.fill(long)
  const anchorTop = async () => field.evaluate(area => {
    const style = getComputedStyle(area)
    return area.scrollHeight - parseFloat(style.paddingBottom) - 36 * parseFloat(style.lineHeight)
  })
  const initial = await anchorTop()
  await select(lines.length, lines.length + repeat.length, initial - 42)
  await search('命中处的新稿')
  const edit = async action => call('edit_chapters', { chapterId, documentId: source.documentId,
    expectedRevision: (await read(source.documentId)).revision, action, commandId: randomUUID() })
  const revised = await edit({ kind: 'create', title: source.chapters[0].title })
  await page.setViewportSize({ width: 750, height: 510 })
  await back()
  const resized = await position()
  const now = await anchorTop()
  assert.ok(now > initial, 'the manuscript must have rewrapped')
  assert.equal(resized.start, lines.length)
  assert.equal(resized.end, lines.length + repeat.length)
  assert.equal(resized.direction, 'backward')
  assert.ok(now >= resized.top && now < resized.top + await field.evaluate(area => area.clientHeight),
    'keep the original line visible after reflow')
  assert.equal((await read(source.documentId)).revision, revised.work.revision)

  // A chapter with the same title and body is still a different chapter.
  await search('命中处的新稿')
  const sibling = revised.work.chapters.find(item => item.id !== chapterId)
  await call('save_document', { request: { projectId, documentId: source.documentId, chapterId: sibling.id,
    expectedRevision: revised.work.revision, commandId: randomUUID(), text: long } })
  await edit({ kind: 'archive' })
  await menu('返回搜索前文档')
  await page.getByText(/搜索前的文稿或章节已不可用/).first().waitFor()
  assert.equal((await position()).chapter, target.targetChapterId)
  assert.equal(await field.inputValue(), changed)
  console.log('PASS search return, undo, guarded retry, session release, reflow and archived origin')
}, {
  timeoutMs: 18000,
  expectedError: command => faulty && ['stage_checkpoint', 'save_document', 'check_document_save'].includes(command),
})
