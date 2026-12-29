// Break only delivery of local optional UI modules. Keep the actual writer,
// SQLite database, search session and checkpoint lifecycle intact.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

await runStudio(async ({ page, request, open, commands }) => {
  const button = name => page.getByRole('button', { name, exact: true })
  const area = page.locator('textarea.prose')
  const [{ id: projectId }] = (await request('list_projects', {})).value
  async function call(command, args = {}) {
    const r = await request(command, { projectId, ...args })
    assert.equal(r.error, undefined, command + ' ' + r.error)
    return r.value
  }
  const recovery = /\/PendingDrafts(?:-[\w-]+\.js|\.tsx)(?:\?|$)/u
  const location = /\/prepareLocation(?:-[\w-]+\.js|\.ts)(?:\?|$)/u
  const urls = await page.evaluate(() => performance.getEntriesByType('resource').map(e => e.name))
  assert.deepEqual(urls.filter(url => recovery.test(url) || location.test(url)), [])
  const text = '入夜以后，海边的雾散了。'
  await area.fill(text)
  await area.press('Control+s')
  await page.locator('.save-state.clean').waitFor()
  await page.route(location, route => route.abort('failed'), { times: 1 })
  await button('视图').click()
  await page.getByRole('menuitem', { name: '项目搜索与引用', exact: true }).click()
  await page.getByLabel('查找文字', { exact: true }).fill('海边的雾')
  await page.getByLabel('类型', { exact: true }).selectOption('text')
  await button('搜索').click()
  await page.getByRole('list', { name: '搜索结果' }).getByRole('button').click()
  await button('打开准确命中').click()
  await page.getByRole('alert').filter({ hasText: '无法加载搜索定位工具' }).first().waitFor()
  assert.equal(await area.inputValue(), text)
  await page.keyboard.press('Escape')
  await page.locator('dialog[open]').waitFor({ state: 'detached' })
  const chapterId = await area.getAttribute('data-document')
  const work = (await call('refresh_project')).works.find(w => w.chapters.some(c => c.id === chapterId))
  const draft = text + '\r\n终于看清了对面的人。'
  await call('stage_checkpoint', { request: { projectId, documentId: work.documentId, chapterId,
    expectedRevision: work.revision, text: draft, commandId: randomUUID() } })
  const before = await call('refresh_project')
  assert.deepEqual(before.drafts.map(d => d.text), [draft])
  const writes = () => commands.filter(c => ['stage_checkpoint', 'save_document', 'resolve_draft'].includes(c))
  const original = writes()
  let release
  const hold = new Promise(resolve => { release = resolve })
  await page.route(recovery, async route => { await hold; await route.abort('failed') }, { times: 1 })
  const gate = page.getByRole('dialog', { name: '待恢复草稿', exact: true })
  try {
    await open()
    await gate.getByRole('status').waitFor()
    await page.keyboard.press('Control+s')
    await page.keyboard.press('Control+g')
    assert.equal(await area.evaluate(el => !!el.closest('[inert]') && el.readOnly), true)
    assert.deepEqual(writes(), original)
  } finally { release() }
  await gate.getByRole('alert').filter({ hasText: '无法加载草稿对照' }).waitFor()
  await button('稍后处理并返回项目库').click()
  await page.locator('button.recent').waitFor()
  assert.deepEqual(writes(), original)
  assert.deepEqual(await call('refresh_project'), before)
  await open()
  await page.getByTestId('recovery-use').click()
  await page.getByTestId('recovery-confirm').click()
  await page.getByTestId('recovery-dialog').waitFor({ state: 'detached' })
  await page.waitForFunction(() => !document.querySelector('textarea.prose')?.readOnly)
  assert.equal(await area.inputValue(), draft.replace('\r\n', '\n'))
  const after = await call('refresh_project')
  assert.deepEqual(after.drafts, [])
  assert.equal(after.works.find(w => w.documentId === work.documentId).chapters.find(c => c.id === chapterId).text, draft)
  console.log('Passed unavailable search navigation, pending and failed recovery modules, safe leave and recovery on restart')
})
