// Read-only delivery review against the native test project's saved assembly.
// Neither the synthetic page nor this harness acquires a publication token.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

let changed = false
await runStudio(async ({ page, open, request, commands }) => {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const call = async (name, args = {}) => {
    const result = await request(name, { projectId, ...args })
    assert.equal(result.error, undefined, name + ' ' + result.error)
    return result.value
  }
  const [{ id: workId, documentId }] = (await call('refresh_project')).works
  let tree = await call('structure_read', { workId, documentId })
  const edit = async action => {
    tree = await call('structure_edit', { request: {
      workId, documentId, expectedRevision: tree.revision, action, commandId: randomUUID(),
    } })
  }
  await edit({ kind: 'createTemplate', name: '交稿核对', description: '合成', levels: ['卷', '幕', '节'] })
  const template = tree.templates.find(t => t.id === tree.templateId)
  let nodeId = null
  for (const [i, title] of ['卷一', '夜行', '站台'].entries()) {
    await edit({ kind: 'create', parentId: nodeId, levelId: template.levels[i].id,
      data: { title, summary: '', notes: '', attributes: {} } })
    nodeId = tree.selectedId
  }
  const save = (v, text) => call('save_variant', { request: {
    projectId, workId, nodeId, variantId: v.id, expectedRevision: v.revision,
    expectedBlockRevision: v.blockRevision, text, copyOnWrite: false, restoreRevisionId: null, commandId: randomUUID(),
  } })
  const variant = async (name, text) => {
    const node = (await call('list_variants', { workId })).nodes.find(node => node.id === nodeId)
    return save(await call('create_variant', { request: {
      projectId, workId, nodeId, expectedNodeRevision: node.revision, name, mode: 'blank', sourceVariantId: null,
      expectedSourceRevision: null, expectedSourceBlockRevision: null, relationType: null, commandId: randomUUID(),
    } }), text)
  }
  const short = await variant('短稿', '短稿\n原文 <保留>。')
  const long = await variant('长稿', '𠮷'.repeat(2047) + '\r\n长稿结尾。')
  const { sourceHash } = await call('list_assemblies', { workId })
  await call('save_assembly', { request: {
    projectId, workId, documentId: null, expectedRevision: 0, sourceHash, title: '夜行', commandId: randomUUID(),
    choices: [short, long].map(v => ({ linkId: null, variantId: v.id, includeTitle: true })),
  } })

  const modal = page.getByRole('dialog', { name: '导出作品', exact: true })
  const button = name => modal.getByRole('button', { name, exact: true })
  const text = modal.getByTestId('export-review-text')
  const summary = modal.locator('[data-testid=export-summary][data-source-hash]')
  const show = async () => {
    await open()
    await page.getByRole('button', { name: '文稿', exact: true }).click()
    await page.getByRole('menuitem', { name: '跨版本组稿', exact: true }).click()
    await page.getByRole('button', { name: '导出组稿', exact: true }).click()
    await summary.waitFor()
  }
  await show()
  const before = await summary.getAttribute('data-source-hash')
  await button('自选章节').click()
  await modal.locator('[data-move=up]').nth(1).click()
  for (const name of ['作品名', '章节名']) await modal.getByRole('checkbox', { name, exact: true }).uncheck()
  await modal.getByRole('checkbox', { name: '每章单独成文件' }).check()
  for (const [format, extension] of Object.entries({ txt: 'txt', markdown: 'md', html: 'html', docx: 'docx', epub: 'epub', pdf: 'pdf' })) {
    await modal.getByRole('combobox', { name: '导出格式' }).selectOption(format)
    await summary.waitFor()
    assert.notEqual(await summary.getAttribute('data-source-hash'), before)
    await button('交稿核对').click()
    const file = modal.getByTestId('export-review-file')
    const selected = modal.getByRole('listbox').getByRole('option', { selected: true })
    assert.equal(await file.textContent(), '夜行\\001-站台.' + extension)
    assert.match(await selected.textContent(), /原第 2 章.*同名/)
    const first = await text.textContent()
    if (format !== 'markdown') assert.equal(first, '𠮷'.repeat(2047) + '\r\n')
    await button('下一段').click()
    const joined = first + await text.textContent()
    if (format === 'markdown') {
      assert.ok(joined.startsWith('```'))
      assert.ok(joined.includes(long.text))
    } else assert.equal(joined, long.text)
    await button('下一同名章 · 2').click()
    assert.equal(await file.textContent(), '夜行\\002-站台.' + extension)
    assert.match(await selected.textContent(), /原第 1 章.*同名/)
    assert.ok((await text.textContent()).includes(short.text))
    if (format !== 'pdf') await button('返回设置').click()
  }

  // A second confirmed save invalidates the assembly source, even though
  // the placement IDs and the assembly revision have not changed.
  const latest = '核对期间从另一处保存的正文。'
  await save(short, latest)
  changed = true
  await button('章首').click()
  await modal.getByRole('alert').filter({ hasText: '版本已变化' }).waitFor()
  assert.equal(await text.count(), 0)
  assert.ok(await button('开始导出').isDisabled())
  await button('重新预览').click()
  await modal.locator('.export-review-wait').getByRole('alert').filter({ hasText: '版本已变化' }).waitFor()
  await button('关闭').click()
  changed = false
  await show()
  await button('交稿核对').click()
  assert.ok((await text.textContent()).includes(latest))
  assert.ok(!commands.some(c => ['choose_export_directory', 'write_export', 'reveal_export'].includes(c)))
  console.log('Passed six review formats, reversed duplicate headings, CRLF scalar boundary, stale assembly and reopen')
}, { timeoutMs: 30000, expectedError: (command, error) => changed && command === 'preview_export' && error === 'REVISION_CONFLICT' })
