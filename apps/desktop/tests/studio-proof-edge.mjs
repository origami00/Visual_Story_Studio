// Independent end-to-end checks for overlapping findings and the hand-off
// to a revision request. Only the two explicitly flagged IPC replies are
// altered. The annotation write, replay and conflicting edit use real SQLite.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

let stale = false, wrongReceipt = false, conflict = false
await runStudio(async ({page,open,request,commands}) => {
  const [{id:projectId}] = (await request('list_projects',{})).value
  const call = async (name,args={}) => {
    const reply = await request(name,{projectId,...args})
    assert.equal(reply.error,undefined,name+' '+reply.error)
    return reply.value
  }
  const area = page.getByRole('textbox',{name:'正文',exact:true})
  const button = name => page.getByRole('button',{name,exact:true})
  const dialog = name => page.getByRole('dialog',{name,exact:true})
  const proof = dialog('文稿校对')
  const marks = dialog('书签与批注')
  const active = proof.locator('.proof-list [aria-pressed=true]')
  const note = marks.getByRole('textbox',{name:'批注内容',exact:true})
  const retry = button('重试原操作')
  const stable = () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
  const focused = el => el.evaluate(e => e === document.activeElement)
  const writes = () => commands.filter(cmd => cmd === 'change_annotation').length

  const chapterId = await area.getAttribute('data-document')
  const read = async () => (await call('refresh_project')).works.find(w => w.chapters.some(c => c.id === chapterId))
  const {id:workId,documentId,revision} = await read()
  const save = (text,expectedRevision) => call('save_document',{request:{
    projectId,documentId,chapterId,text,expectedRevision,commandId:randomUUID(),
  }})
  const entries = expectedRevision => call('list_annotations',{workId,documentId,expectedRevision})
  const line = '【待补】🌊海边清晨。'
  const raw = '𠮷风起了。\r\n'+line+'\r'+line
  const start = raw.replace(/\r\n?/g,'\n').lastIndexOf(line)
  const saved = await save(raw,revision)
  await open()

  const resumed = async () => {
    await button('继续校对').click()
    await proof.getByText('3 处待核对').waitFor()
    assert.match(await active.innerText(),/相邻重复段/)
    assert.equal(await proof.locator('mark').textContent(),line)
  }
  const located = async () => {
    await proof.waitFor({state:'detached'})
    await page.waitForFunction(([start,line]) => {
      const a = document.activeElement
      return a?.matches('textarea.prose') && a.selectionStart === start &&
        a.value.slice(start,a.selectionEnd) === line
    },[start,line])
  }
  await button('文稿').click()
  await page.getByRole('menuitem',{name:'文稿校对',exact:true}).click()
  await proof.getByText('3 处待核对').waitFor()
  await active.press('End')
  await active.getByText('相邻重复段').waitFor()
  await active.press('Enter')
  await located()
  await resumed()
  stale = true
  await active.press('Enter')
  await proof.getByRole('alert').filter({hasText:'文稿已变化'}).waitFor()
  await stable()
  assert.equal(await focused(active),true)
  assert.equal(writes(),0)
  stale = false
  await page.keyboard.press('Enter')
  await located()
  console.log('Passed same-offset findings, mixed line endings, stale path rejection and keyboard retry')

  await resumed()
  await button('写修改建议').click()
  await note.waitFor()
  assert.equal(await marks.locator('blockquote').textContent(),line)
  await note.fill('第一次核对')
  await note.press('Control+End')
  const cdp = await page.context().newCDPSession(page)
  try {
    await cdp.send('Input.imeSetComposition',{text:'中文',selectionStart:2,selectionEnd:2})
    await page.keyboard.press('Escape')
    await page.keyboard.press('Enter')
    await cdp.send('Input.insertText',{text:'中文'})
  } finally { await cdp.detach() }
  assert.equal(await note.inputValue(),'第一次核对中文')
  assert.equal(await focused(note),true)
  assert.equal(writes(),0)
  await page.keyboard.press('Enter')
  await page.keyboard.insertText('复查后保留')
  const body = '第一次核对中文\n复查后保留'
  assert.equal(await note.inputValue(),body)
  wrongReceipt = true
  await button('保存批注').click()
  await retry.waitFor()
  await stable()
  assert.equal(await focused(retry),true)
  assert.equal(await note.evaluate(el => el.readOnly),true)
  assert.equal(await note.inputValue(),body)
  assert.equal(writes(),1)
  await page.evaluate(() => window.synthetic.close())
  await stable()
  assert.equal(await page.evaluate(() => window.synthetic.closed),false)
  await page.keyboard.press('Enter')
  await marks.getByText('已添加批注',{exact:true}).waitFor()
  assert.equal(writes(),2)
  const rows = await entries(saved)
  assert.equal(rows.length,1)
  const row = rows[0]
  assert.deepEqual([row.kind,row.chapterId,row.start,row.quote,row.body,row.version],
    ['revision_request',chapterId,start,line,body,1])
  assert.equal((await read()).chapters.find(c => c.id === chapterId).text,raw)
  console.log('Passed composition, ordinary newline, wrong receipt, close guard and a single replayed suggestion')

  await button('关闭书签与批注').click()
  await resumed()
  await button('写修改建议').click()
  await note.fill('合成冲突期间保留这份草稿')
  const updated = raw.replace('𠮷风','清晨风')
  const newer = await save(updated,saved)
  conflict = true
  await button('保存批注').click()
  await marks.getByRole('alert').filter({hasText:'正文已变化'}).waitFor()
  await page.evaluate(() => window.synthetic.close())
  await stable()
  assert.equal(await page.evaluate(() => window.synthetic.closed),false)
  assert.equal(await note.inputValue(),'合成冲突期间保留这份草稿')
  assert.deepEqual((await entries(newer)).map(item => item.id),[row.id])
  assert.equal((await read()).chapters.find(c => c.id === chapterId).text,updated)
  assert.equal(await page.evaluate(() => JSON.stringify({...localStorage,...sessionStorage}).includes('合成冲突期间')),false)
  console.log('Passed a native revision conflict after opening the suggestion, preserving draft and latest text')
}, {
  timeoutMs:16000,
  expectedError:(cmd,error) => conflict && cmd === 'change_annotation' && error === 'REVISION_CONFLICT',
  afterReply(cmd,reply) {
    if (stale && cmd === 'refresh_project') reply.value.path += '-stale'
    if (wrongReceipt && cmd === 'change_annotation') {
      wrongReceipt = false
      reply.value.id = randomUUID()
    }
  },
})
