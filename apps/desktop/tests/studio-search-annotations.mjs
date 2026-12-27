// All changes go to the one-use SQLite fixture. Duplicate anchors are intentional.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

let captured
await runStudio(async ({ page, request, open, commands }) => {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const call = async (command, args = {}) => {
    const reply = await request(command, { projectId, ...args })
    assert.equal(reply.error, undefined, command + ' ' + reply.error)
    return reply.value
  }
  const { targetDocumentId: documentId, targetChapterId: chapterId, targetWorkId: workId } = await call('test_search_seed')
  let expectedRevision = (await call('refresh_project')).works.find(w => w.documentId === documentId).revision
  const change = action => call('change_annotation', {
    request: { workId, documentId, expectedRevision, action, commandId: randomUUID() },
  })
  const save = async text => {
    expectedRevision = await call('save_document', {
      request: { projectId, documentId, chapterId, expectedRevision, text, commandId: randomUUID() },
    })
  }
  const quote = '白帆𠮷'
  const raw = '🌊前景' + quote + '。\r\n两行文字之间。\r\n远处' + quote + '，再次出海。'
  const original = raw.replaceAll('\r\n', '\n')
  const start = original.lastIndexOf(quote)
  const body = '海边的来信。\n'.repeat(100) + '🌊再看这一处回声\n' + '另一页。\n'.repeat(25)
  await save(raw)
  let note = await change({ op: 'create', kind: 'author_note', body, target: { chapterId, start, quote } })
  const mark = await change({ op: 'create', kind: 'bookmark', body,
    target: { chapterId, start: original.indexOf(quote), quote } })
  await open()
  const prose = page.locator('textarea.prose')
  const sourceId = await prose.getAttribute('data-document')
  const source = '搜索之前的修改还在。'
  await prose.fill(source)
  const button = name => page.getByRole('button', { name, exact: true })
  const menu = async name => {
    await button('视图').click()
    await page.getByRole('menuitem', { name, exact: true }).click()
  }
  const hits = page.getByRole('list', { name: '搜索结果' }).getByRole('button')
  const search = async (term, count = 2) => {
    await menu('项目搜索与引用')
    await page.getByLabel('查找文字', { exact: true }).fill(term)
    await page.getByLabel('类型', { exact: true }).selectOption('comment')
    captured = undefined
    await button('搜索').click()
    await hits.first().waitFor()
    assert.equal(await hits.count(), count)
    assert.ok(captured.hits.every(h => h.target.context.chapterId === chapterId))
  }
  const result = (id, field) => {
    const index = captured.hits.findIndex(h => h.target.id === id && h.field === field)
    assert.ok(index >= 0)
    return hits.nth(index)
  }
  const preview = async (id, field) => {
    const hit = result(id, field)
    await hit.getByText('第 1 章', { exact: true }).waitFor()
    await hit.click()
    await button('打开准确命中').waitFor()
    assert.equal(await hit.getAttribute('aria-pressed'), 'true')
  }
  const inspect = async (id, field, term) => {
    await preview(id, field)
    await button('打开准确命中').click()
    const owner = page.locator('[data-entity-kind="comment"][data-entity-id="' + id + '"]')
    await owner.locator('[data-search-field="' + field + '"][data-search-located="true"]:focus').waitFor()
    assert.equal(await page.evaluate(() => window.getSelection()?.toString()), term)
    assert.ok(await owner.evaluate(section => {
      const r = getSelection().getRangeAt(0).getBoundingClientRect()
      const bounds = section.getBoundingClientRect()
      return r.top >= bounds.top && r.bottom <= bounds.bottom
    }), 'the matched excerpt must be inside the visible detail pane')
    assert.equal(await prose.getAttribute('data-document'), chapterId)
  }
  await search('回声')
  await inspect(note.id, 'body', '回声')
  assert.equal(await prose.inputValue(), original)
  await button('定位原文').click()
  await page.waitForFunction(({ start, end }) => {
    const p = document.querySelector('textarea.prose')
    return document.activeElement === p && p.selectionStart === start && p.selectionEnd === end
  }, { start, end: start + quote.length })
  await menu('返回搜索前文档')
  await page.waitForFunction(id => document.querySelector('textarea.prose')?.dataset.document === id, sourceId)
  assert.equal(await prose.inputValue(), source)
  await search(quote)
  await inspect(mark.id, 'quote', quote)
  await button('编辑').click()
  await page.getByLabel('书签名称').fill('这个修改应当受到保护')
  await button('关闭书签与批注').click()
  await button('继续编辑').click()
  assert.equal(await page.getByLabel('书签名称').inputValue(), '这个修改应当受到保护')
  await button('关闭书签与批注').click()
  await button('放弃修改').click()

  // A failed preview must not leave the previous row's Open action on screen.
  await search('回声')
  await preview(mark.id, 'body')
  note = await change({ op: 'edit', ...note, body: '另一处回声' })
  await result(note.id, 'body').click()
  await page.getByRole('alert').filter({ hasText: '重新搜索' }).waitFor()
  assert.equal(await button('打开准确命中').count(), 0)
  await button('关闭搜索').click()

  // Removing just the second occurrence must never relocate the note to the first.
  await save(original.slice(0, start) + '风浪' + original.slice(start + quote.length))
  const rows = await call('list_annotations', { workId, documentId, expectedRevision })
  const lost = rows.find(r => r.id === note.id)
  assert.equal(lost.start, null)
  assert.ok(lost.version > note.version)
  assert.equal(rows.find(r => r.id === mark.id).start, original.indexOf(quote))
  await open()
  await search(quote)
  await inspect(note.id, 'quote', quote)
  for (const title of ['定位原文', '重新定位', '添加批注', '添加书签'])
    assert.ok(await button(title).isDisabled(), title)
  assert.equal(await page.getByLabel('段落编号').inputValue(), '')
  await button('关闭书签与批注').click()
  await search('回声')
  await preview(note.id, 'body')
  await change({ op: 'setStatus', id: lost.id, version: lost.version, status: 'dismissed' })
  await button('打开准确命中').click()
  await page.getByRole('alert').filter({ hasText: '重新搜索' }).waitFor()
  await button('关闭搜索').click()
  await search('回声', 1)
  await inspect(mark.id, 'body', '回声')
  assert.ok(!commands.includes('change_annotation'), 'navigation must never write to an annotation')
  console.log('PASS annotation/quote spans, duplicate anchors, guard, stale preview, orphan inspection and dismissal')
}, {
  timeoutMs: 18000,
  afterReply(command, reply) { if (command === 'project_search') captured = reply.value },
  expectedError: (cmd, error) => cmd === 'project_search_resolve' &&
    ['SEARCH_STALE', 'SEARCH_TARGET_UNAVAILABLE'].includes(error),
})
