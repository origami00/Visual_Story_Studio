// Real temporary SQLite transactions and receipts. The native TXT picker, an
// initial busy refusal and dropped IPC replies are simulated in the browser.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { join } from 'node:path'
import { runStudio } from './studio-native.mjs'

let rejecting = false
await runStudio(async ({page, request, commands, open}) => {
  const [{id: projectId}] = (await request('list_projects', {})).value
  const call = async (command, args = {}) => {
    const result = await request(command, {projectId, ...args})
    assert.equal(result.error, undefined, command + ' ' + result.error)
    return result.value
  }
  const disk = () => call('refresh_project')
  const snapshot = async label => {
    if (process.env.VSS_DRAFT_EVIDENCE_DIR) await page.screenshot({
      path: join(process.env.VSS_DRAFT_EVIDENCE_DIR, 'save-draft-' + label + '.png'),
    })
  }
  const {sourceDocumentId, targetDocumentId} = await call('test_search_seed')
  const work = (state, documentId) => state.works.find(w => w.documentId === documentId)
  const source = work(await disk(), sourceDocumentId)
  const other = await call('test_search_second_document', {workId: source.id})
  let target = work(await disk(), targetDocumentId)
  for (const chapter of target.chapters) {
    const result = await call('edit_chapters', {
      documentId: target.documentId, expectedRevision: target.revision,
      chapterId: chapter.id, action: {kind: 'rename', title: '潮汐表'}, commandId: randomUUID(),
    })
    target = result.work
  }
  const [first, second] = target.chapters
  const stage = async (documentId, chapterId, text) => {
    const w = work(await disk(), documentId)
    await call('stage_checkpoint', {request: {
      projectId, documentId, chapterId, text, expectedRevision: w.revision, commandId: randomUUID(),
    }})
  }
  await stage(sourceDocumentId, source.chapters[0].id, '　远山的主稿。⛴️')
  await stage(other.documentId, other.chapterId, '远山的另一份文稿。🌊\r\n未确认的结尾。')
  await stage(targetDocumentId, first.id, '第一份草稿，𠮷野。\r\n\r\n她留在渡口。')
  await stage(targetDocumentId, second.id, '第二份草稿，𠮷野。\n她上了船。')
  const before = await disk()
  const drafts = before.drafts
  assert.equal(drafts.length, 4)
  assert.ok(drafts.every(d => d.canRestore))
  const draftFor = id => drafts.find(d => d.chapterId === id)
  const primary = draftFor(source.chapters[0].id)
  const alternate = draftFor(other.chapterId)
  const [selected, sibling] = drafts[0].chapterId === second.id
    ? [draftFor(first.id), draftFor(second.id)] : [draftFor(second.id), draftFor(first.id)]
  assert.notEqual(selected.id, drafts[0].id)

  const dialog = page.getByTestId('recovery-dialog')
  const button = id => dialog.getByTestId('recovery-' + id)
  const row = d => dialog.locator('[data-draft-id="' + d.id + '"]')
  const progress = async count => {
    await button('progress').filter({hasText: '已处理 ' + count + ' / 4 份'}).waitFor()
    assert.equal(await button('entry').count(), 4 - count)
  }
  const compare = async (draft, state = before) => {
    await row(draft).click()
    assert.equal(await row(draft).getAttribute('aria-pressed'), 'true')
    const w = work(state, draft.documentId)
    const chapter = w.chapters.find(c => c.id === draft.chapterId)
    const details = await dialog.locator('dd').allTextContents()
    assert.deepEqual(details.slice(0, 2), [w.title, chapter.title])
    assert.equal(details[3], '草稿基线 ' + draft.baseRevision + ' · 当前磁盘 ' + w.revision)
    await dialog.locator('[data-testid="history-compare"][aria-busy="false"]').waitFor()
    for (const [side, text] of [['left', chapter.text], ['right', draft.text]]) {
      const original = await dialog.getByTestId('history-compare-' + side).locator('.hc-text').allTextContents()
      assert.equal(original.join(''), text)
    }
  }
  await open()
  await progress(0)
  assert.match(await row(draftFor(first.id)).innerText(), /第 1 章 · 潮汐表/)
  assert.match(await row(draftFor(second.id)).innerText(), /第 2 章 · 潮汐表/)
  assert.match(await row(alternate).innerText(), /检索副稿/)
  for (const draft of drafts) await compare(draft)
  await row(drafts.at(-1)).press('Home')
  assert.equal(await row(drafts[0]).getAttribute('aria-pressed'), 'true')
  await row(drafts[0]).press('ArrowDown')
  assert.equal(await row(drafts[1]).getAttribute('aria-pressed'), 'true')
  await row(drafts[1]).press('End')
  await page.setViewportSize({width: 755, height: 535})
  await page.waitForFunction(() => {
    const row = document.querySelector('[data-draft-id][aria-pressed=true]')
    const bounds = row.getBoundingClientRect()
    const container = row.parentElement.getBoundingClientRect()
    return bounds.left >= container.left && bounds.right <= container.right
  })
  await row(drafts.at(-1)).press('ArrowLeft')
  assert.equal(await row(drafts.at(-2)).getAttribute('aria-pressed'), 'true')
  await page.setViewportSize({width: 1216, height: 764})
  await page.keyboard.press('Control+s')
  assert.equal(commands.filter(name => name === 'save_document' || name === 'resolve_draft').length, 0)
  await button('later').click()
  await dialog.waitFor({state: 'detached'})
  await page.locator('button.recent').first().waitFor()
  assert.deepEqual((await disk()).drafts, drafts)
  await open()
  await progress(0)
  console.log('PASS same-name chapters, second manuscript, full-text comparisons, keyboard and defer all')

  await page.evaluate(() => {
    const invoke = window.__TAURI_INTERNALS__.invoke
    const proof = window.draftProof = {requests: [], exports: []}
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === 'export_draft') {
        proof.exports.push(args)
        if (proof.cancelExport) { proof.cancelExport = false; return null }
        return '合成目录/草稿-' + proof.exports.length + '.txt'
      }
      if (command === 'resolve_draft') {
        proof.requests.push(args)
        if (proof.busy) { proof.busy = false; throw new Error('PROJECT_BUSY') }
      }
      const result = await invoke(command, args)
      if (command === 'resolve_draft' && proof.loseReply) {
        proof.loseReply = false
        throw new Error('MIGRATION_COMMIT_UNKNOWN')
      }
      if (command === 'refresh_project' && proof.loseDirectory) {
        proof.loseDirectory = false
        return {...result, drafts: []}
      }
      return result
    }
  })
  const proof = () => page.evaluate(() => window.draftProof)
  const set = notes => page.evaluate(notes => Object.assign(window.draftProof, notes), notes)
  await compare(sibling)
  await set({cancelExport: true})
  await button('backup').click()
  await dialog.getByRole('alert').filter({hasText: '已取消另存'}).waitFor()
  assert.equal(await button('backup').evaluate(el => document.activeElement === el), true)
  await page.keyboard.press('Enter')
  await dialog.getByText(/已备份，草稿仍待处理/).waitFor()
  assert.deepEqual((await proof()).exports.map(e => e.text), [sibling.text, sibling.text])
  assert.equal((await proof()).requests.length, 0)
  assert.deepEqual((await disk()).drafts, drafts)
  await compare(selected)
  await snapshot('directory')
  await button('use').click()
  await dialog.getByText(/另有 1 份草稿将无法直接恢复/).waitFor()
  assert.equal(await row(sibling).isDisabled(), true)
  assert.equal(await button('cancel').evaluate(el => document.activeElement === el), true)
  await page.keyboard.press('Enter')
  await button('use').waitFor()
  assert.equal((await proof()).requests.length, 0)

  await page.setViewportSize({width: 755, height: 535})
  await button('use').click()
  await snapshot('confirm-compact')
  await set({busy: true})
  await button('confirm').click()
  await dialog.getByRole('alert').filter({hasText: '项目正被占用'}).waitFor()
  assert.deepEqual((await disk()).drafts, drafts)
  await call('test_search_fault', {enabled: true})
  rejecting = true
  await button('confirm').click()
  await button('retry').waitFor()
  assert.deepEqual((await disk()).drafts, drafts, 'the chapter transaction must roll back the draft consumption')
  await call('test_search_fault', {enabled: false})
  rejecting = false
  await set({loseReply: true})
  await button('retry').click()
  await dialog.getByRole('alert').filter({hasText: '无法确认上次写入结果'}).waitFor()
  await progress(0)
  assert.equal(await row(sibling).isDisabled(), true)
  const after = await disk()
  assert.equal(work(after, targetDocumentId).revision, target.revision + 1)
  assert.equal(work(after, targetDocumentId).chapters.find(c => c.id === selected.chapterId).text, selected.text)
  assert.deepEqual(after.drafts.find(d => d.id === sibling.id), {...sibling, canRestore: false})
  assert.deepEqual(after.drafts.find(d => d.id === primary.id), primary)
  assert.deepEqual(after.drafts.find(d => d.id === alternate.id), alternate)
  await button('retry').click()
  await progress(1)
  const {requests} = await proof()
  assert.deepEqual(requests, Array(4).fill({
    projectId, request: {documentId: targetDocumentId, chapterId: selected.chapterId,
      checkpointId: selected.id, hash: selected.hash, action: 'recover', expectedRevision: target.revision,
      commandId: requests[0].request.commandId},
  }))
  assert.deepEqual(await disk(), after)
  await page.setViewportSize({width: 1216, height: 764})
  await compare(sibling, after)
  assert.match(await row(sibling).innerText(), /需另存/)
  assert.equal(await button('use').isDisabled(), true)
  await snapshot('sibling')
  console.log('PASS backup without retirement, confirmation scope, rollback, missing receipt and same-command replay')

  await set({busy: true})
  await button('copy').click()
  await dialog.getByRole('alert').filter({hasText: /项目正被占用.*合成目录\/草稿-3\.txt.*草稿仍待处理.*重新选择目录/}).waitFor()
  assert.deepEqual(await disk(), after)
  await set({cancelExport: true})
  await button('copy').click()
  await dialog.getByRole('alert').filter({hasText: '已取消另存'}).waitFor()
  assert.equal((await proof()).requests.length, 5, 'cancelling a new pick must not retire the draft using the old path')
  assert.deepEqual(await disk(), after)
  await set({loseDirectory: true})
  await button('copy').click()
  await button('retry').waitFor()
  assert.equal(await row(primary).isDisabled(), true)
  await button('retry').click()
  await progress(2)
  await dialog.getByText(/草稿副本已保存到 合成目录\/草稿-5\.txt/).waitFor()
  const copied = await proof()
  assert.deepEqual(copied.exports.map(e => e.text), Array(5).fill(sibling.text))
  assert.equal(copied.requests.length, 7)
  assert.deepEqual(copied.requests[4], copied.requests[5])
  assert.deepEqual(copied.requests[5], copied.requests[6])
  assert.equal(copied.requests[4].request.expectedRevision, target.revision + 1)
  assert.equal(copied.requests[4].request.checkpointId, sibling.id)
  assert.equal(copied.requests[4].request.action, 'copy')
  const remaining = await disk()
  assert.deepEqual(work(remaining, targetDocumentId), work(after, targetDocumentId))
  assert.deepEqual(remaining.drafts.map(d => d.id).sort(), [primary.id, alternate.id].sort())

  await compare(alternate, remaining)
  await button('disk').click()
  await button('confirm').click()
  await progress(3)
  const last = await disk()
  assert.deepEqual(last.drafts, [primary])
  assert.deepEqual(work(last, other.documentId), work(before, other.documentId))
  await compare(primary, last)
  await button('use').click()
  await button('confirm').click()
  await dialog.waitFor({state: 'detached'})
  assert.equal(await page.locator('textarea.prose').inputValue(), primary.text)
  const final = await disk()
  assert.deepEqual(final.drafts, [])
  assert.equal(work(final, sourceDocumentId).revision, source.revision + 1)
  assert.deepEqual(work(final, targetDocumentId), work(after, targetDocumentId))
  assert.deepEqual(work(final, other.documentId), work(before, other.documentId))
  await open()
  assert.equal(await dialog.count(), 0)
  assert.deepEqual(await disk(), final)
  console.log('PASS stale sibling TXT, reselect after refusal, cancelled picker, lost directory, disk, restore and clean reopen')
}, {
  startupTimeoutMs: 900000,
  timeoutMs: 25000,
  expectedError: (command, error) => rejecting && command === 'resolve_draft' &&
    error === '无法访问作品数据，请检查项目文件和磁盘空间。',
})
