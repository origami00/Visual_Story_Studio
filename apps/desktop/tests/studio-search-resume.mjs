// A bookmark must survive switching documents, but must not confer any native
// authority. All rows and references below come from the isolated SQLite project.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

let captured, latestPage, delay, faulty = false
await runStudio(async ({ page, request, open, commands }) => {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const call = async (command, args = {}) => {
    const reply = await request(command, { projectId, ...args })
    assert.equal(reply.error, undefined, command + ' ' + reply.error)
    return reply.value
  }
  const ids = await call('test_search_seed')
  const { targetDocumentId: documentId, targetChapterId: chapterId, targetWorkId: workId } = ids
  const work = (await call('refresh_project')).works.find(w => w.documentId === documentId)
  const quote = '检索灯塔'
  const start = work.chapters[0].text.replace(/\r\n?/g, '\n').indexOf(quote)
  const change = action => call('change_annotation', { request: {
    workId, documentId, expectedRevision: work.revision, commandId: randomUUID(), action,
  } })
  const notes = new Map()
  for (let i = 0; i < 27; i++) {
    const note = await change({ op: 'create', kind: 'author_note', body: '检索灯塔上的脚印。',
      target: { chapterId, start, quote } })
    notes.set(note.id, note)
  }
  await open()
  const prose = page.locator('textarea.prose')
  const original = await prose.getAttribute('data-document')
  assert.notEqual(original, chapterId)
  const button = name => page.getByRole('button', { name, exact: true })
  const menu = async name => {
    await button('视图').click()
    await page.getByRole('menuitem', { name, exact: true }).click()
  }
  const noBookmark = async () => {
    await button('视图').click()
    assert.equal(await page.getByRole('menuitem', { name: '继续上次搜索', exact: true })
      .and(page.locator(':enabled')).count(), 0)
    await page.keyboard.press('Escape')
  }
  const query = page.getByLabel('查找文字', { exact: true })
  const type = page.getByLabel('类型', { exact: true })
  const scope = page.getByLabel('作品', { exact: true })
  const worldScope = page.getByLabel('关联世界', { exact: true })
  const hits = page.getByRole('list', { name: '搜索结果' }).getByRole('button')
  const pressed = hits.and(page.locator('[aria-pressed=true]'))
  const focused = element => element.and(page.locator(':focus')).waitFor()
  const visible = async element => {
    assert.ok(await element.evaluate(el => {
      const r = el.getBoundingClientRect()
      return el.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2))
    }), 'the selected result must be visible without scrolling the dialog')
  }
  const openNote = async hit => {
    await button('打开准确命中').click()
    const owner = page.locator('[data-entity-kind="comment"][data-entity-id="' + hit.target.id + '"]')
    await owner.locator('[data-search-field="' + hit.field + '"][data-search-located=true]:focus').waitFor()
    assert.equal(await page.evaluate(() => getSelection().toString()), quote)
    await button('关闭书签与批注').click()
    assert.equal(await prose.getAttribute('data-document'), chapterId)
  }
  const resume = () => menu('继续上次搜索')
  const source = () => page.waitForFunction(id =>
    document.querySelector('textarea.prose')?.dataset.document === id, original)

  await noBookmark()
  await menu('项目搜索与引用')
  await query.fill(quote)
  await scope.selectOption(workId)
  await type.selectOption('comment')
  await button('搜索').click()
  await button('下一页').click()
  await focused(hits.first())
  assert.equal(await hits.count(), 4)
  const preceding = captured.hits[0].target.id
  const initial = latestPage
  const selected = initial.hits[1]
  await hits.nth(1).click()
  await openNote(selected)

  await page.setViewportSize({ width: 750, height: 510 })
  await resume()
  await focused(pressed)
  await visible(pressed)
  await visible(button('打开准确命中'))
  assert.equal(await query.inputValue(), quote)
  assert.equal(await scope.inputValue(), workId)
  assert.equal(await type.inputValue(), 'comment')
  assert.equal(latestPage.offset, 50)
  assert.notEqual(latestPage.snapshotId, initial.snapshotId)
  assert.notEqual(latestPage.hits[1].id, selected.id)
  assert.equal(latestPage.hits[1].target.id, selected.target.id)
  assert.equal(await hits.nth(1).getAttribute('aria-pressed'), 'true')
  assert.ok((await request('project_search_page', {
    request: { projectId, snapshotId: initial.snapshotId, offset: 50 },
  })).error, 'the prior hit lease must already have been released')
  await page.keyboard.press('ArrowUp')
  await focused(hits.first())
  await page.keyboard.press('ArrowUp')
  await page.getByText('第 1 页', { exact: true }).waitFor()
  await focused(hits.last())
  await visible(hits.last())
  await page.keyboard.press('ArrowDown')
  await page.getByText('第 2 页', { exact: true }).waitFor()
  await focused(hits.first())
  const next = latestPage.hits[0]
  assert.equal(next.target.id, selected.target.id)
  assert.notEqual(next.field, selected.field)
  await page.keyboard.press('Enter')
  await focused(button('打开准确命中'))
  await openNote(next)
  await resume()
  await focused(pressed)
  await focused(hits.first())
  await button('返回搜索前的文档').click()
  await source()
  console.log('PASS fresh page and row, duplicate fields, narrow focus, cross-page arrows and original document')

  // Editing the very same record must suppress automatic selection even
  // though every occurrence (including the edited one) still matches.
  await change({ op: 'edit', ...notes.get(next.target.id), body: '检索灯塔上的脚印仍在。' })
  await resume()
  await page.getByRole('status').filter({ hasText: '请重新选择' }).waitFor()
  assert.equal(await hits.count(), 4)
  assert.equal(await pressed.count(), 0)
  assert.equal(await button('打开准确命中').count(), 0)
  await focused(query)
  await source()
  await hits.first().click()
  await openNote(latestPage.hits[0])
  await menu('返回搜索前文档')
  await source()

  // Two earlier fields disappear. The verified row now belongs on page 1.
  await change({ op: 'setStatus', ...notes.get(preceding), status: 'dismissed' })
  await resume()
  await focused(pressed)
  await visible(pressed)
  // The saved page is checked first, then the original capture can be reused.
  await page.getByText('第 1 页', { exact: true }).waitFor()
  assert.equal(captured.hits[48].target.id, next.target.id)
  assert.equal(await hits.nth(48).getAttribute('aria-pressed'), 'true')
  await button('关闭搜索').click()

  // Resuming goes through the writer's save barrier, including retries.
  const draft = '先保存搜索前文稿里新写的一段。'
  await call('test_search_fault', { enabled: true })
  faulty = true
  try {
    await prose.fill(draft)
    const catalogs = commands.filter(c => c === 'project_search_catalog').length
    await resume()
    await page.getByRole('alert').first().waitFor()
    assert.equal(commands.filter(c => c === 'project_search_catalog').length, catalogs)
    assert.equal(await query.count(), 0)
    assert.equal(await prose.inputValue(), draft)
  } finally {
    await call('test_search_fault', { enabled: false })
    faulty = false
  }
  // Hold a freshly verified preview until *after* cancellation.
  const reached = Promise.withResolvers()
  const pending = Promise.withResolvers()
  delay = async () => { reached.resolve(); await pending.promise }
  let timer
  try {
    await resume()
    await Promise.race([reached.promise, new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error('resume did not revalidate the selected hit')), 15000)
    })])
    await button('取消并释放').click()
    await focused(query)
  } finally { clearTimeout(timer); pending.resolve() }
  await page.getByRole('status').filter({ hasText: '已释放' }).waitFor()
  assert.equal(await hits.count(), 0)
  assert.equal(await pressed.count(), 0)
  assert.ok((await request('project_search_page', { request: { projectId, snapshotId: captured.snapshotId,
    offset: 0 } })).error)
  await button('关闭搜索').click()
  await noBookmark()
  assert.equal(await prose.inputValue(), draft)
  console.log('PASS stale row refused, shifted row found, failed save retried, cancellation discarded late preview and bookmark')

  // Following a semantic seed retains the selected result, not the seed or a
  // different path to a same-named destination.
  await page.setViewportSize({ width: 1180, height: 710 })
  await menu('跨作品与世界关系检索')
  await query.fill('检索设定源')
  await type.selectOption('world')
  await button('搜索').click()
  const world = hits.filter({ hasText: '世界 · 检索平行世界' })
  await world.click()
  const path = () => captured.hits.find(h => h.target.id === ids.otherWorldId).evidence
  const earlier = path()
  assert.equal(earlier.steps.length, 2)
  await button('打开原始命中').click()
  await page.locator('[data-entity-id="' + ids.loreId + '"] [data-search-located=true]').waitFor()
  await page.locator('dialog.story-panel').press('Escape')
  await page.locator('dialog.story-panel').waitFor({ state: 'detached' })
  await resume()
  await focused(world)
  await page.getByLabel('匹配路径', { exact: true }).waitFor()
  assert.notEqual(path().seed.id, earlier.seed.id)
  assert.deepEqual(path().steps.map(step => step.id), earlier.steps.map(step => step.id))
  assert.equal(await world.getAttribute('aria-pressed'), 'true')
  assert.equal(await type.inputValue(), 'world')
  assert.equal(await query.inputValue(), '检索设定源')
  await button('关闭搜索').click()

  // Two worlds have identical descriptions. An edit to the resumed query
  // must remove the old preview before a new search can use another scope.
  await menu('项目搜索与引用')
  assert.equal(await query.inputValue(), '')
  await query.fill('世界精确定位片段')
  await worldScope.selectOption(ids.worldId)
  await type.selectOption('world')
  await button('搜索').click()
  await hits.click()
  await button('打开准确命中').click()
  await page.locator('[data-entity-id="' + ids.worldId + '"] [data-search-located=true]').waitFor()
  await page.locator('dialog.story-panel').press('Escape')
  await page.locator('dialog.story-panel').waitFor({ state: 'detached' })
  await resume()
  await focused(pressed)
  assert.equal(await worldScope.inputValue(), ids.worldId)
  assert.equal(await hits.count(), 1)
  await query.fill(quote)
  assert.equal(await hits.count(), 0)
  assert.equal(await button('打开准确命中').count(), 0)
  await worldScope.selectOption('')
  await scope.selectOption(workId)
  await type.selectOption('text')
  await button('搜索').click()
  await hits.first().click()
  await page.getByRole('button', { name: /^所在文档 ·/ }).click()
  await page.waitForFunction(id => document.querySelector('textarea.prose:focus')?.dataset.document === id, chapterId)
  await resume()
  await focused(pressed)
  assert.equal(await type.inputValue(), 'text')
  assert.equal(captured.hits[0].target.id, chapterId)
  await button('关闭搜索').click()
  // The previous work filter may disappear. Never rerun with "all works".
  await menu('返回搜索前文档')
  await source()
  const before = commands.filter(c => c === 'project_search').length
  await call('test_search_archive', { workId })
  await resume()
  await page.getByRole('status').filter({ hasText: '范围已变化' }).waitFor()
  assert.equal(await scope.inputValue(), workId)
  assert.ok(await button('搜索').isDisabled())
  assert.equal(commands.filter(c => c === 'project_search').length, before)
  await scope.selectOption('')
  assert.ok(await button('搜索').isEnabled())
  await button('清除上次搜索').click()
  await button('关闭搜索').click()
  await noBookmark()
  await menu('项目搜索与引用')
  await query.fill('搜索前文稿')
  await type.selectOption('text')
  await button('搜索').click()
  await hits.first().click()
  await button('打开准确命中').click()
  await focused(prose)
  await button('视图').click()
  assert.ok(await page.getByRole('menuitem', { name: '继续上次搜索', exact: true }).isEnabled())
  await page.keyboard.press('Escape')
  await open()
  await noBookmark()
  assert.equal(await prose.inputValue(), draft)
  console.log('PASS semantic seed returns to its path, unavailable filters block search, reopened project has no bookmark')
}, {
  timeoutMs: 20000,
  expectedError: command => faulty && ['save_document', 'check_document_save', 'stage_checkpoint'].includes(command),
  async afterReply(command, reply) {
    if (command === 'project_search') captured = reply.value
    if (command === 'project_search' || command === 'project_search_page') latestPage = reply.value
    if (command === 'project_search_resolve' && delay) {
      const pause = delay
      delay = undefined
      await pause()
    }
  },
})
