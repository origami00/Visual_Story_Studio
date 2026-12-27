// Exercise the production projections and editors over the local Rust service.
// All changes use the synthetic project's ordinary commands.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

let captured
await runStudio(async ({ page, request, commands, open }) => {
  const projectId = (await request('list_projects', {})).value[0].id
  async function call(command, args = {}) {
    const reply = await request(command, { projectId, ...args })
    assert.ok(!reply.error, command + ' ' + reply.error)
    return reply.value
  }
  const ids = await call('test_search_seed')
  const documentId = ids.sourceDocumentId
  async function mutate(domain, action) {
    const { revision } = await call(`read_${domain}_graph`)
    return call(`mutate_${domain}_graph`, { request: {
      projectId, documentId, expectedRevision: revision, commandId: randomUUID(), action,
    } })
  }
  const event = (await call('read_event_graph')).events.find(item => item.id === ids.eventId)
  const timeline = (await call('read_timeline_graph')).timelines.find(item => item.id === ids.timelineId)
  const tags = ['点明潮声', '🌊𠮷潮声回收', '揭开旧案']
  const setTags = narrativeFunctions => mutate('event', { kind: 'putEvent', event: { ...event, narrativeFunctions } })
  const setModel = timeModel => mutate('timeline', { kind: 'putTimeline', timeline: { ...timeline, timeModel } })
  await setTags(tags)
  await setModel('self_consistent_loop')
  const sibling = { ...timeline, id: randomUUID(), worldId: ids.otherWorldId, timeModel: 'self_consistent_loop' }
  await mutate('timeline', { kind: 'putTimeline', timeline: sibling })
  const prose = page.locator('textarea.prose')
  const body = '核对叙事时保留原稿。🌊'
  const chapter = await prose.getAttribute('data-document')
  await prose.fill(body)
  const button = name => page.getByRole('button', { name, exact: true })
  async function preview(kind, id, field, text, label) {
    await button('视图').click()
    await page.getByRole('menuitem', { name: '项目搜索与引用', exact: true }).click()
    await page.getByLabel('查找文字', { exact: true }).fill(text)
    await page.getByLabel('类型', { exact: true }).selectOption(kind)
    captured = undefined
    await button('搜索').click()
    const results = page.getByRole('list', { name: '搜索结果' }).getByRole('button')
    await results.first().waitFor()
    const index = captured.hits.findIndex(hit => hit.target.id === id && hit.field === field)
    assert.ok(index >= 0, JSON.stringify(captured.hits.map(hit => [hit.field, hit.target.id])))
    await results.nth(index).getByText(label, { exact: true }).waitFor()
    await results.nth(index).click()
    await page.getByText('依据：' + label, { exact: true }).waitFor()
    return captured.hits[index].target
  }
  async function visit(kind, id, field, text, label, worldId) {
    const target = await preview(kind, id, field, text, label)
    await button('打开准确命中').click()
    const fieldElement = page.locator(`[data-entity-kind="${kind}"][data-entity-id="${id}"] [data-search-field="${field}"][data-search-located="true"]`)
    await fieldElement.waitFor()
    assert.equal(await fieldElement.evaluate(el => document.activeElement === el), true)
    assert.equal(await page.evaluate(() => window.getSelection()?.toString()), text)
    if (worldId) assert.equal(await page.getByLabel('选择世界', { exact: true }).inputValue(), worldId)
    await page.locator('dialog.story-panel').press('Escape')
    await page.locator('dialog.story-panel').waitFor({ state: 'detached' })
    assert.equal(await prose.inputValue(), body)
    assert.equal(await prose.getAttribute('data-document'), chapter)
    return target
  }
  async function rejectStale(change) {
    await change()
    await button('打开准确命中').click()
    await page.getByRole('alert').filter({ hasText: '内容已变化' }).waitFor()
    assert.equal(await page.locator('dialog.story-panel').count(), 0)
    await button('关闭搜索').click()
    assert.equal(await prose.inputValue(), body)
  }
  const second = await visit('storyEvent', event.id, 'functions/1', '潮声', '叙事功能 · 第 2 项')
  assert.equal(second.selection.start, 4)
  assert.equal(captured.hits.filter(hit => hit.target.id === event.id).length, 2)
  await preview('storyEvent', event.id, 'functions/1', '潮声', '叙事功能 · 第 2 项')
  await rejectStale(() => setTags([tags[1], tags[0], tags[2]]))
  await visit('storyEvent', event.id, 'functions/0', '潮声回收', '叙事功能 · 第 1 项')
  await page.setViewportSize({ width: 830, height: 615 })
  await visit('timeline', sibling.id, 'timeModelLabel', '洽循环', '时间模型', sibling.worldId)
  await visit('timeline', timeline.id, 'timeModel', 'consistent_loop', '时间模型标识', timeline.worldId)
  await preview('timeline', timeline.id, 'timeModelLabel', '自洽循环', '时间模型')
  await rejectStale(() => setModel('branching'))
  await open()
  await visit('timeline', timeline.id, 'timeModelLabel', '分支', '时间模型', timeline.worldId)
  await visit('storyEvent', event.id, 'functions/1', '点明潮声', '叙事功能 · 第 2 项')
  assert.ok(!commands.includes('mutate_event_graph') && !commands.includes('mutate_timeline_graph'))
  console.log('PASS event tags, Unicode selection, same-name timelines in two worlds, localized and raw models, stale rejection and reopen')
}, {
  timeoutMs: 30000, startupTimeoutMs: 900000,
  afterReply(command, response) { if (command === 'project_search') captured = response.value },
  expectedError: (command, error) => command === 'project_search_resolve' && error === 'SEARCH_STALE',
})
