import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

let captured
await runStudio(async ({ page, open, request, commands }) => {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  async function call(command, args = {}) {
    const reply = await request(command, { projectId, ...args })
    assert.equal(reply.error, undefined, command + ' ' + reply.error)
    return reply.value
  }
  const source = page.locator('textarea.prose')
  const startingChapter = await source.getAttribute('data-document')
  const prose = '打开变体不替换这段独立文稿。'
  await source.fill(prose)
  const { targetWorkId: workId, targetDocumentId: documentId } = await call('test_search_seed')
  const structure = async action => {
    const current = await call('structure_read', { workId, documentId })
    return call('structure_edit', { request: {
      workId, documentId, expectedRevision: current.revision, commandId: randomUUID(), action,
    } })
  }
  const view = await structure({ kind: 'createTemplate', name: '正文变体检索', description: '', levels: ['幕', '场'] })
  const levels = view.templates.find(t => t.id === view.templateId).levels
  const node = async (parentId, level, title) => (await structure({
    kind: 'create', parentId, levelId: levels[level].id, data: { title, summary: '', notes: '', attributes: {} },
  })).selectedId
  const parent = await node(null, 0, '港口')
  const originalNode = await node(parent, 1, '潮起')
  const referenceNode = await node(parent, 1, '潮落')
  const catalog = () => call('list_variants', { workId })
  const create = async (nodeId, from) => {
    const record = (await catalog()).nodes.find(n => n.id === nodeId)
    return call('create_variant', { request: {
      projectId, workId, nodeId, expectedNodeRevision: record.revision, commandId: randomUUID(),
      name: '同名🌊航海稿', mode: from ? 'reference' : 'blank', sourceVariantId: from?.id ?? null,
      expectedSourceRevision: from?.revision ?? null, expectedSourceBlockRevision: from?.blockRevision ?? null,
      relationType: from ? 'references' : null,
    } })
  }
  const save = (variant, text) => call('save_variant', { request: {
    projectId, workId, nodeId: variant.nodeId, variantId: variant.id, commandId: randomUUID(),
    expectedRevision: variant.revision, expectedBlockRevision: variant.blockRevision,
    text, copyOnWrite: false, restoreRevisionId: null,
  } })
  const body = '🌊𠮷\r\n'.repeat(160) + '潮汐之钟\r\n' + '客轮靠岸。\r\n'.repeat(64)
  const owner = await save(await create(originalNode), body)
  const reference = await create(referenceNode, owner)
  assert.notEqual(reference.id, owner.id)
  assert.equal(reference.blockId, owner.blockId)
  const button = name => page.getByRole('button', { name, exact: true })
  const menu = async name => {
    await button('视图').click()
    await page.getByRole('menuitem', { name, exact: true }).click()
  }
  const area = page.getByLabel('变体正文', { exact: true })
  async function preview(variant, field, text) {
    await menu('项目搜索与引用')
    await page.getByLabel('查找文字', { exact: true }).fill(text)
    await page.getByLabel('类型', { exact: true }).selectOption('contentVariant')
    captured = undefined
    await button('搜索').click()
    const hits = page.getByRole('list', { name: '搜索结果' }).getByRole('button')
    await hits.first().waitFor()
    assert.equal(captured.hits.length, 2)
    const index = captured.hits.findIndex(h => h.target.id === variant.id && h.field === field)
    assert.ok(index >= 0)
    const label = await hits.nth(index).innerText()
    assert.ok(label.includes(variant.reference ? '潮落 · 同名🌊航海稿' : '潮起 · 同名🌊航海稿'))
    if (field === 'text' && variant.reference) assert.ok(label.includes(' · 引用'))
    await hits.nth(index).click()
    await button('打开准确命中').waitFor()
  }
  async function visit(variant, field, text) {
    await preview(variant, field, text)
    await button('打开准确命中').click()
    await area.waitFor()
    assert.equal(await area.getAttribute('data-entity-id'), variant.id)
    assert.equal(await page.getByLabel('故事节点', { exact: true }).inputValue(), variant.nodeId)
    assert.equal(await area.isEditable(), !variant.reference)
    if (field === 'text') {
      await page.waitForFunction(match => {
        const el = document.activeElement
        return el instanceof HTMLTextAreaElement && el.value.slice(el.selectionStart, el.selectionEnd) === match
      }, text)
      assert.ok(await area.evaluate(el => {
        const first = parseFloat(getComputedStyle(el).paddingTop)
        const lines = el.value.slice(0, el.selectionStart).split('\n').length - 1
        const top = first + lines * parseFloat(getComputedStyle(el).lineHeight) - el.scrollTop
        return top >= 0 && top < el.clientHeight
      }), 'show the selected line in the scrolling variant field')
    } else {
      await page.locator('.variant-toolbar strong:focus').waitFor()
      assert.equal(await page.evaluate(() => window.getSelection()?.toString()), text)
    }
    await button('返回作品').click()
    await source.waitFor()
  }
  await visit(reference, 'text', '潮汐之钟')
  await menu('返回搜索前文档')
  await page.waitForFunction(id => document.querySelector('textarea.prose')?.dataset.document === id, startingChapter)
  assert.equal(await source.inputValue(), prose)
  await visit(owner, 'title', '🌊航海')
  await visit(owner, 'text', '潮汐之钟')
  await preview(reference, 'text', '潮汐之钟')
  const revised = body.replace('潮汐之钟', '改写后的钟声')
  await save(owner, revised)
  await button('打开准确命中').click()
  await page.getByRole('alert').filter({ hasText: '重新搜索' }).waitFor()
  assert.equal(await area.count(), 0)
  await button('关闭搜索').click()
  await open()
  await visit(reference, 'text', '改写后的钟声')
  const variants = (await catalog()).nodes.flatMap(n => n.variants)
  for (const original of [owner, reference]) {
    const current = variants.find(v => v.id === original.id)
    assert.equal(current.reference, original.reference)
    assert.equal(current.blockId, original.blockId)
    assert.equal(current.text, revised)
  }
  assert.ok(!commands.some(c => ['create_variant', 'save_variant', 'set_primary_variant'].includes(c)))
  console.log('PASS duplicate variant names, shared reference identity, cross-work return, UTF-16 selection, stale block and reopen')
}, {
  timeoutMs: 30000,
  afterReply(command, reply) { if (command === 'project_search') captured = reply.value },
  expectedError: (cmd, error) => cmd === 'project_search_resolve' && error === 'SEARCH_STALE',
})
