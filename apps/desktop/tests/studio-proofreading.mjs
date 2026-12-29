// Exercise the built-in proofreader on the real disposable Studio project.
// The native window signal and one deliberately stale IPC reply are simulated.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {runStudio} from './studio-native.mjs'

let stale = false
let saveFailure = false
await runStudio(async ({page,commands,request,open}) => {
  const [{id:projectId}] = (await request('list_projects',{})).value
  async function call(command,args = {}) {
    const result = await request(command,{projectId,...args})
    assert.equal(result.error,undefined,command+' '+result.error)
    return result.value
  }
  const area = page.getByRole('textbox',{name:'正文',exact:true})
  const button = name => page.getByRole('button',{name,exact:true})
  const dialog = page.getByRole('dialog',{name:'文稿校对',exact:true})
  const results = dialog.getByRole('group',{name:'校对疑点'})
  const context = dialog.getByRole('article',{name:'核对原文'})
  const chosen = results.locator('[aria-pressed=true]')
  const scope = dialog.getByRole('combobox',{name:'校对范围'})
  const filter = dialog.getByRole('combobox',{name:'校对类别'})
  const selection = () => area.evaluate(a=>[a.dataset.document,a.value.slice(a.selectionStart,a.selectionEnd),document.activeElement===a])
  const start = async () => {
    await button('文稿').click()
    await page.getByRole('menuitem',{name:'文稿校对',exact:true}).click()
  }
  const finish = async () => {
    await button('结束校对').click()
    await dialog.waitFor({state:'detached'})
  }
  const wait = async (id,value) => {
    await dialog.waitFor({state:'detached'})
    await page.waitForFunction(([id,value])=>{
      const a=document.activeElement
      return a?.matches('textarea.prose') && !a.readOnly && a.dataset.document===id &&
        a.value.slice(a.selectionStart,a.selectionEnd)===value
    },[id,value])
    assert.deepEqual(await selection(),[id,value,true])
  }
  const first = await area.getAttribute('data-document')
  const read = async () => (await call('refresh_project')).works.find(w=>w.chapters.some(c=>c.id===first))
  let work = await read()
  const {documentId}=work
  async function add(id) {
    const result=await call('edit_chapters',{documentId,chapterId:id,expectedRevision:work.revision,
      commandId:randomUUID(),action:{kind:'create',title:work.chapters[0].title}})
    work=result.work
    return result.selectedId
  }
  async function save(id,text) {
    work.revision=await call('save_document',{request:{projectId,documentId,chapterId:id,text,
      expectedRevision:work.revision,commandId:randomUUID()}})
  }
  const second=await add(first), third=await add(second)
  const repeat='最后一班渡船已经开走。'
  const a='许澄站在岸边。\r\n'+repeat
  const b=repeat+'\r\n她抬起头，。\r里面有【待补】\n海岸\u200b线。  '
  const c=Array.from({length:64},(_,i)=>'航标 '+(i+1)+'。。').join('\n')
  await save(first,a);await save(second,b);await save(third,c)
  await open()
  await page.waitForFunction(()=>document.activeElement?.matches('textarea.prose'))
  const before=commands.filter(x=>x==='save_document').length
  await start()
  await chosen.getByText('相邻重复段',{exact:true}).waitFor()
  assert.equal(await context.locator('mark').innerText(),repeat)
  assert.match(await context.innerText(),/第 2 章 · 第 1 行 · 第 1 列/)
  await page.evaluate(()=>window.synthetic.close())
  await dialog.getByText('请先完成当前操作或关闭对话框，再退出。').waitFor()
  assert.equal(await page.evaluate(()=>window.synthetic.closed),false)
  await button('查看前一处 · 第 1 章 · 第 2 行 · 第 1 列').click()
  await wait(first,repeat)
  await button('继续校对').click()
  await chosen.getByText('相邻重复段',{exact:true}).waitFor()
  await button('略过此处').click()
  await chosen.getByText('标点连写',{exact:true}).waitFor()
  await button('恢复全部略过（1）').click()
  await chosen.getByText('相邻重复段',{exact:true}).waitFor()
  await scope.selectOption(second)
  await filter.selectOption('trailing')
  await chosen.getByText('行尾空白',{exact:true}).waitFor()
  assert.equal(await context.locator('mark').textContent(),'··')
  await button('定位到正文').click()
  await wait(second,'  ')
  assert.equal(commands.filter(x=>x==='save_document').length,before)
  console.log('Passed same-title chapter boundary, skipped and restored findings, exact whitespace and read-only review')
  await area.press('Backspace')
  await button('继续校对').click()
  await dialog.getByText('当前范围未发现上述疑点。').waitFor()
  assert.equal((await read()).chapters[1].text,b.trimEnd())
  await filter.selectOption('placeholder')
  await context.getByText('【待补】',{exact:true}).waitFor()
  stale=true
  await button('定位到正文').click()
  await dialog.getByRole('alert').filter({hasText:'文稿已变化'}).waitFor()
  assert.equal(await area.getAttribute('data-document'),second)
  assert.equal((await read()).chapters[1].text,b.trimEnd())
  stale=false
  await button('定位到正文').click()
  await wait(second,'【待补】')
  await page.keyboard.insertText('一封信。')
  await button('继续校对').click()
  await dialog.getByText('当前范围未发现上述疑点。').waitFor()
  await finish()
  await area.press('Control+z')
  assert.equal(await area.inputValue(),b.trimEnd().replace(/\r\n?/g,'\n'),'same-chapter proofing preserves native undo')
  await area.press('Control+y')
  const revised = b.trimEnd().replace('【待补】','一封信。')
  assert.equal(await area.inputValue(),revised.replace(/\r\n?/g,'\n'))
  console.log('Passed stale reply rejection and fresh exact target, undo, redo, mixed line endings and rescan')

  await area.press('F3')
  const query=page.getByRole('textbox',{name:'查找命令'})
  await query.fill('文稿校对')
  await query.press('Enter')
  await scope.selectOption(third)
  await dialog.getByText('64 处待核对').waitFor()
  await button('下一页').click()
  assert.match(await context.innerText(),/第 31 行/)
  await chosen.press('End')
  await context.getByText(/第 64 行/).waitFor()
  await chosen.press('Enter')
  await wait(third,'。。')
  assert.equal(await area.evaluate(a=>a.selectionEnd===a.value.length&&a.scrollTop>0),true)
  await page.keyboard.insertText('。')
  await button('继续校对').click()
  await dialog.getByText('63 处待核对').waitFor()
  await page.setViewportSize({width:480,height:650})
  await chosen.waitFor()
  assert.equal(await dialog.evaluate(d=>d.scrollWidth<=d.clientWidth && d.getBoundingClientRect().right<=innerWidth),true)
  await dialog.press('Escape')
  await dialog.waitFor({state:'detached'})
  assert.equal(await button('继续校对').count(),0)
  await page.setViewportSize({width:1216,height:764})
  assert.equal(await page.evaluate(()=>JSON.stringify(localStorage).includes('许澄站在岸边')),false)
  console.log('Passed command search, keyboard navigation, paging, offscreen selection and compact display')

  await call('test_save_fault',{enabled:true})
  saveFailure=true
  await area.press('Control+End')
  await page.keyboard.insertText('\n她终于松开了缆绳。')
  await start()
  await page.locator('.save-state.error').waitFor()
  assert.equal(await dialog.count(),0)
  assert.equal((await read()).chapters[2].text,c.slice(0,-1))
  await call('test_save_fault',{enabled:false})
  saveFailure=false
  await start()
  await chosen.waitFor()
  await finish()
  await page.evaluate(()=>window.synthetic.close())
  await page.waitForFunction(()=>window.synthetic.closed)
  await open()
  assert.deepEqual((await read()).chapters.map(ch=>ch.text),[a,revised,c.slice(0,-1)+'\n她终于松开了缆绳。'])
  console.log('Passed save failure, retry, close and exact SQLite reopen')
},{timeoutMs:15000,expectedError:(_command,error)=>saveFailure&&error==='MIGRATION_SQL_FAILED',
  afterReply(command,data) {
    if(stale && command==='refresh_project') {
      const w=data.value.works.find(row=>row.chapters.length===3)
      w.chapters[0].text+='已改'
    }
  },
})
