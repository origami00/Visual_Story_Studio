// The ordinary manuscript is read through the same saved SQLite selection as
// native export. The test bridge accepts neither a destination nor a write.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

let stale = false
await runStudio(async ({page, request, open, commands}) => {
  const [{id: projectId}] = (await request('list_projects', {})).value
  const call = async (name, args = {}) => {
    const response = await request(name, {projectId, ...args})
    assert.equal(response.error, undefined, name + ' ' + response.error)
    return response.value
  }
  const documentId = await page.getByLabel('当前作品',{exact:true}).inputValue()
  const disk = async () => (await call('refresh_project')).works.find(w => w.documentId === documentId)
  let work = await disk()
  const first = work.chapters[0].id
  const edit = async (chapterId, action) => {
    const result = await call('edit_chapters', {documentId, chapterId, action,
      expectedRevision: work.revision, commandId: randomUUID()})
    work = result.work
    return result.selectedId
  }
  const save = async (chapterId, text) => {
    await call('save_document', {request: {projectId, documentId, chapterId, text,
      expectedRevision: work.revision, commandId: randomUUID()}})
    work = await disk()
  }
  await edit(first, {kind: 'rename', title:'归途'})
  await save(first, '她收起了旧地图。')
  const second = await edit(first, {kind:'create', title:'归途'})
  // CR is the last scalar of the first page. The following LF must stay with
  // it even though this makes the page one scalar longer than the default.
  const long = '𠮷'.repeat(2047) + '\r\n' + '塔上的风向标。'.repeat(470) + '灯灭了。'
  await save(second, long)
  const empty = await edit(second, {kind:'create', title:'待写'})
  const archived = await edit(empty, {kind:'create', title:'已撤下'})
  await edit(archived, {kind:'archive'})
  const options = {format:'txt', split:true, includeWork:false, includeChapter:false, bom:true,
    indent:false, separation:'blank', lineEnding:'original', fileStem:'雾港'}
  const query = {projectId, workId:work.id, documentId, revision:work.revision, chapterIds:[second, first, empty], options}
  const preview = (params = query, review = null) => call('preview_export', {request:params, token:null, review})
  const reject = async (params, review, pattern, token = null) => {
    const result = await request('preview_export', {projectId, request:params, token, review})
    assert.match(result.error, pattern)
  }
  const snap = await preview()
  assert.deepEqual(snap.items.map(item => item.chapterId), query.chapterIds)
  assert.deepEqual(snap.files, ['001-归途.txt','002-归途.txt','003-待写.txt'])
  assert.equal(snap.items.at(-1).characters, 0)
  const cursor = {sourceHash:snap.sourceHash, chapterId:second, page:1}
  const firstPart = await preview(query, cursor)
  assert.equal(firstPart.text, '𠮷'.repeat(2047) + '\r\n')
  const lastPart = await preview(query, {...cursor,page:null})
  assert.equal(firstPart.pages, 3)
  assert.equal(lastPart.page, 3)
  const middle = await preview(query, {...cursor,page:2})
  assert.equal(firstPart.text + middle.text + lastPart.text, long)
  assert.equal((await preview(query,{...cursor, chapterId:empty})).text, '')
  await reject(query, {...cursor,page:4}, /超出本章范围/)
  await reject(query, {...cursor,chapterId:archived}, /不在本次导出范围/)
  await reject({...query,chapterIds:[first,second,empty]}, cursor, /正文发生了变化/)
  await reject({...query,chapterIds:[second,archived]}, null, /已归档/)
  await reject({...query,chapterIds:[second,second]}, null, /重复/)
  await reject({...query,chapterIds:[]}, null, /至少选择/)
  await reject({...query,revision:query.revision-1}, null, /版本已变化/)
  await reject({...query,documentId:randomUUID()}, null, /版本已变化/)
  await reject(query, cursor, /UNSUPPORTED_TEST_COMMAND/, randomUUID())
  console.log('Passed real SQLite selection, UTF-8, CRLF, empty and archived chapters, changed order and stale revisions')

  await open()
  const before = await disk()
  const mark = commands.length
  await page.getByTestId('open-export').click()
  const panel = page.getByRole('dialog',{name:'导出作品'})
  const click = name => panel.getByRole('button',{name,exact:true}).click()
  const summary = panel.locator('[data-testid=export-summary][data-source-hash]')
  const pageText = panel.getByTestId('export-review-text')
  await summary.waitFor()
  await click('自选章节')
  await panel.locator('[data-move=up]').nth(1).click()
  await panel.getByRole('checkbox', {name:'每章单独成文件'}).check()
  await summary.waitFor()
  assert.equal(await summary.getAttribute('data-source-hash'), snap.sourceHash)
  await click('交稿核对')
  assert.ok((await pageText.textContent()).includes('𠮷𠮷𠮷'))
  await click('章末')
  assert.ok((await pageText.textContent()).endsWith('灯灭了。'))
  await click('下一同名章 · 2')
  assert.ok((await pageText.textContent()).endsWith('她收起了旧地图。'))
  await click('下一空章 · 1')
  await panel.getByText(/本章没有非空白正文/).waitFor()
  await pageText.waitFor()
  assert.equal(await panel.getByRole('button',{name:'开始导出'}).isEnabled(),false)
  assert.deepEqual(await disk(), before)

  // A concurrent save makes this directory obsolete. Do not show old excerpts
  // as the requested chapter or offer a write from an unconfirmed snapshot.
  await save(first, '改稿后才有的结尾。')
  stale = true
  await click('下一同名章 · 2')
  await panel.getByRole('alert').filter({hasText:/版本已变化/}).waitFor()
  assert.equal(await pageText.count(),0)
  assert.equal(await panel.getByRole('button',{name:'开始导出'}).isEnabled(),false)
  await click('关闭')
  await panel.waitFor({state:'hidden'})
  assert.ok(!commands.slice(mark).some(name => ['write_export','choose_export_directory','save_document'].includes(name)))
  assert.equal((await disk()).chapters.find(ch => ch.id === first).text,'改稿后才有的结尾。')

  await call('stage_checkpoint',{request:{projectId, documentId, chapterId:first, text:'未确认的草稿。',
    expectedRevision:work.revision, commandId:randomUUID()}})
  const current = {...query,revision:work.revision}
  await reject(current, null, /未处理的草稿/)
  await reject(current, cursor, /未处理的草稿/)
  const other = await preview({...current, chapterIds:[second]})
  assert.equal(other.items[0].chapterId,second)
  assert.equal((await call('refresh_project')).drafts.length,1)
  console.log('Passed reordered namesakes, live invalidation, no write or picker, and selected-only recovery guard')
}, {timeoutMs:18000, expectedError:(name,message) => stale && name === 'preview_export' && /版本已变化/.test(message)})
