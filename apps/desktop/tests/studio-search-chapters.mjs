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
  const { targetDocumentId: documentId, targetChapterId: first } = await call('test_search_seed')
  let work = (await call('refresh_project')).works.find(w => w.documentId === documentId)
  const second = work.chapters[1].id
  const title = '🌊𠮷返潮'
  const edit = async (chapterId, action) => {
    const result = await call('edit_chapters', {
      documentId, expectedRevision: work.revision, chapterId, action, commandId: randomUUID(),
    })
    work = result.work
  }
  await edit(first, { kind: 'rename', title })
  await edit(second, { kind: 'rename', title })
  const body = '岸上，𠮷正在等一班船。\n'.repeat(180) + '同名章节的第二份正文。\n' + '潮声依旧。\n'.repeat(80)
  work.revision = await call('save_document', {
    request: { projectId, documentId, chapterId: second, expectedRevision: work.revision, text: body, commandId: randomUUID() },
  })
  await open()
  const prose = page.locator('textarea.prose')
  const button = name => page.getByRole('button', { name, exact: true })
  const menu = async name => {
    await button('视图').click()
    await page.getByRole('menuitem', { name, exact: true }).click()
  }
  const find = async (item, number, count) => {
    await menu('项目搜索与引用')
    await page.getByLabel('查找文字', { exact: true }).fill('返潮')
    await page.getByLabel('类型', { exact: true }).selectOption('chapter')
    captured = undefined
    await button('搜索').click()
    const hits = page.getByRole('list', { name: '搜索结果' }).getByRole('button')
    await hits.first().waitFor()
    assert.equal(await hits.count(), count)
    const index = captured.hits.findIndex(hit => hit.target.context.chapterId === item)
    assert.ok(index >= 0)
    assert.notEqual(captured.hits[index].target.id, item)
    await hits.nth(index).getByText('第 ' + number + ' 章', { exact: true }).waitFor()
    await hits.nth(index).click()
    await button('打开准确命中').waitFor()
  }
  const land = async (id, expected) => {
    await button('打开准确命中').click()
    const heading = page.locator('h1[data-entity-kind="chapter"]:focus')
    await heading.waitFor()
    assert.equal(await heading.getAttribute('data-entity-id'), id)
    assert.equal(await page.evaluate(() => window.getSelection()?.toString()), '返潮')
    assert.equal(await prose.getAttribute('data-document'), id)
    assert.equal(await prose.inputValue(), expected)
    assert.ok(await prose.isVisible())
  }
  const sourceId = await prose.getAttribute('data-document')
  const source = '搜索之前的输入应当保留。'
  await prose.fill(source)
  await find(second, 2, 2)
  await land(second, body)
  const openTitle = async (term, id, expectedChapter) => {
    await menu('项目搜索与引用')
    await page.getByLabel('查找文字', { exact: true }).fill(term)
    await page.getByLabel('类型', { exact: true }).selectOption('document')
    await button('搜索').click()
    const hits = page.getByRole('list', { name: '搜索结果' }).getByRole('button')
    await hits.first().waitFor()
    const index = captured.hits.findIndex(hit => hit.target.id === id)
    assert.ok(index >= 0)
    await hits.nth(index).click()
    await button('打开准确命中').click()
    const focus = page.locator('[data-entity-kind="document"]:focus')
    await focus.waitFor()
    assert.equal(await focus.getAttribute('data-entity-id'), id)
    assert.equal(await page.evaluate(() => window.getSelection()?.toString()), term)
    assert.equal(await prose.getAttribute('data-document'), expectedChapter)
  }
  await menu('返回搜索前文档')
  await page.waitForFunction(id => document.querySelector('textarea.prose')?.dataset.document === id, sourceId)
  assert.equal(await prose.inputValue(), source)
  await menu('项目搜索与引用')
  await page.getByLabel('查找文字', { exact: true }).fill('第二份正文')
  await page.getByLabel('类型', { exact: true }).selectOption('text')
  await button('搜索').click()
  await page.getByRole('list', { name: '搜索结果' }).getByRole('button').click()
  await button('打开准确命中').click()
  await page.waitForFunction(() => {
    const el = document.querySelector('textarea.prose')
    return document.activeElement === el && el.value.slice(el.selectionStart, el.selectionEnd) === '第二份正文'
  })
  const visible = await prose.evaluate(el => {
    const first = parseFloat(getComputedStyle(el).paddingTop)
    const top = first + 180 * parseFloat(getComputedStyle(el).lineHeight) - el.scrollTop
    return top >= 0 && top < el.clientHeight
  })
  assert.ok(visible, 'the selected line must be visible in a long chapter')
  const sibling = await call('test_search_second_document', { workId: work.id })
  await openTitle('正文', documentId, second)
  await openTitle('副稿', sibling.documentId, sibling.chapterId)
  await menu('返回搜索前文档')
  await page.waitForFunction(id => document.querySelector('textarea.prose')?.dataset.document === id, second)
  assert.equal(await prose.inputValue(), body)
  await button('阅读作品').click()
  await find(first, 1, 2)
  await land(first, work.chapters[0].text.replace(/\r\n?/g, '\n'))
  await find(second, 2, 2)
  await edit(second, { kind: 'rename', title: '后来的标题' })
  await button('打开准确命中').click()
  await page.getByRole('alert').filter({ hasText: '重新搜索' }).waitFor()
  assert.equal(await prose.getAttribute('data-document'), first)
  await button('关闭搜索').click()
  await edit(second, { kind: 'rename', title })
  await edit(first, { kind: 'archive' })
  await open()
  await find(second, 1, 1)
  await land(second, body)
  assert.ok(!commands.includes('edit_chapters'), 'navigation must never mutate a chapter')
  console.log('PASS chapter title identity, Unicode span, saved input, reading mode, stale rename and archive on reopen')
}, {
  timeoutMs: 30000,
  afterReply(command, reply) { if (command === 'project_search') captured = reply.value },
  expectedError: (cmd, error) => cmd === 'project_search_resolve' && error === 'SEARCH_STALE',
})
