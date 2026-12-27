// A full page of duplicate matches must leave the preview usable. Exercise the
// real result list, keyboard focus, paging and the guarded native callbacks.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

let releaseConfirmation
let confirmationReached
let waitForConfirmation = false
let resolutions = 0
await runStudio(async ({ page, request, open }) => {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const call = async (command, args = {}) => {
    const reply = await request(command, { projectId, ...args })
    assert.equal(reply.error, undefined, command + ' ' + reply.error)
    return reply.value
  }
  const { targetDocumentId: documentId, targetChapterId: chapterId } = await call('test_search_seed')
  const work = (await call('refresh_project')).works.find(w => w.documentId === documentId)
  const quote = '检索灯塔'
  const start = work.chapters[0].text.replace(/\r\n?/g, '\n').indexOf(quote)
  for (let i = 1; i <= 26; i++) {
    await call('change_annotation', { request: {
      workId: work.id, documentId, expectedRevision: work.revision, commandId: randomUUID(),
      action: { op: 'create', kind: 'author_note', body: '检索线索 ' + i + ' · 灯塔上的脚印来自哪里？',
        target: { chapterId, start, quote } },
    } })
  }
  await open()
  const prose = page.locator('textarea.prose')
  const source = await prose.getAttribute('data-document')
  assert.notEqual(source, chapterId)
  const button = name => page.getByRole('button', { name, exact: true })
  const hits = page.getByRole('list', { name: '搜索结果' }).getByRole('button')
  const dialog = page.getByRole('dialog', { name: '项目搜索与引用' })
  const search = page.getByLabel('查找文字', { exact: true })
  const action = button('打开准确命中')
  const focused = async element => {
    await element.and(page.locator(':focus')).waitFor()
  }
  const inView = async element => {
    assert.ok(await element.evaluate(el => {
      const rect = el.getBoundingClientRect()
      const at = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2)
      return el.contains(at)
    }), 'control must be visible and clickable')
  }
  await button('视图').click()
  await page.getByRole('menuitem', { name: '项目搜索与引用', exact: true }).click()
  await focused(search)
  await button('搜索').click()
  await dialog.getByRole('alert').waitFor()
  assert.equal(await search.getAttribute('aria-describedby'), await dialog.getByRole('alert').getAttribute('id'))
  await search.fill('检索')
  await page.getByLabel('类型', { exact: true }).selectOption('comment')
  await search.press('Enter')
  await hits.first().waitFor()
  assert.equal(await hits.count(), 50)
  await focused(search)
  await page.keyboard.press('ArrowDown')
  await focused(hits.first())
  await page.keyboard.press('End')
  await focused(hits.last())
  await hits.last().press('Enter')
  await focused(action)
  await inView(action)
  await inView(hits.last())
  await inView(button('下一页'))
  assert.match(await hits.last().innerText(), /文稿：正文/)
  if (process.env.VSS_SEARCH_PANEL_SCREENSHOT)
    await page.screenshot({ path: process.env.VSS_SEARCH_PANEL_SCREENSHOT })
  await page.keyboard.press('Tab')
  await focused(button('返回结果'))
  await page.keyboard.press('Enter')
  await focused(hits.last())
  await page.keyboard.press('ArrowUp')
  await focused(hits.nth(48))
  await page.keyboard.press('Home')
  await focused(hits.first())
  await page.keyboard.press('ArrowDown')
  await focused(hits.nth(1))
  await button('下一页').click()
  await dialog.getByText('第 2 页', { exact: true }).waitFor()
  await focused(hits.first())
  assert.equal(await hits.count(), 2)
  assert.equal(await action.count(), 0)
  await button('上一页').click()
  await dialog.getByText('第 1 页', { exact: true }).waitFor()
  await focused(hits.first())
  for (const [width, height] of [[750, 510], [720, 680], [580, 760], [1180, 685]]) {
    await page.setViewportSize({ width, height })
    await hits.last().click()
    await action.waitFor()
    await inView(action)
    await inView(button('返回结果'))
    await inView(button('下一页'))
    await inView(button('关闭搜索'))
    assert.ok(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight))
    assert.ok(await dialog.locator('.project-search').evaluate(el =>
      el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight), 'the shell should not require scrolling')
  }

  // Cancel while the writer is re-resolving the selected hit, *after* the
  // initial resolve. Even a successful late response must not switch editors.
  let timeout
  const checked = new Promise((resolve, reject) => {
    confirmationReached = resolve
    timeout = setTimeout(() => reject(new Error('The writer did not reach the final confirmation')), 18000)
  })
  waitForConfirmation = true
  try {
    await action.click()
    await checked
    await button('取消并释放').click()
    await focused(search)
    assert.equal(await hits.count(), 0)
  } finally { clearTimeout(timeout); releaseConfirmation?.() }
  // The modal continues to protect the writer until Escape. The transient
  // navigation lock must end independently of the dialog's read-only guard.
  await page.locator('.foot-message[title="正在核对并定位搜索目标"]').waitFor({ state: 'detached' })
  await search.fill('检索线索')
  await button('搜索').click()
  await hits.first().waitFor()
  assert.equal(await hits.count(), 26)
  assert.equal(await prose.getAttribute('data-document'), source)
  assert.equal(await page.getByRole('dialog', { name: '书签与批注' }).count(), 0)
  await page.keyboard.press('Escape')
  await dialog.waitFor({ state: 'detached' })
  await page.waitForFunction(() => document.querySelector('textarea.prose')?.readOnly === false, null, { timeout: 2500 })
  await focused(button('视图'))
  console.log('PASS paged results, focus return, narrow controls and cancelled navigation')
}, {
  timeoutMs: 18000,
  async afterReply(command) {
    if (waitForConfirmation && command === 'project_search_resolve' && ++resolutions === 3) {
      waitForConfirmation = false
      await new Promise(resolve => { releaseConfirmation = resolve; confirmationReached() })
    }
  },
})
