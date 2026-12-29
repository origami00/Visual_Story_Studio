// Actual React + actual Rust/SQLite business service over a test-only stdio
// adapter. No Windows FolderGuard, picker or Tauri process is impersonated.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'
import { createServer } from 'vite'
const root=fileURLToPath(new URL('../',import.meta.url))
const testName='annotations::tests::ui_bridge::sqlite_ui_bridge'
const runner=process.env.VSS_SERVICE_RUNNER
const rust=spawn(runner||'cargo',
  runner ? ['--exact',testName,'--ignored','--nocapture'] :
    ['test','--locked','--manifest-path','src-tauri/Cargo.toml',testName,'--','--ignored','--nocapture'],
  {cwd:root,env:{...process.env,VSS_ANNOTATION_UI_BRIDGE:'1'},stdio:['pipe','pipe','pipe']})
let serial=0,readyResolve,readyReject,started=false
const ready=new Promise((yes,no)=>{readyResolve=yes;readyReject=no})
const pending=new Map(),diagnostics=[]
rust.stderr.on('data',data=>diagnostics.push(String(data)))
createInterface({input:rust.stdout}).on('line',line=>{
  if(line.includes('VSS_RPC_READY')){started=true;readyResolve()}
  const at=line.indexOf('VSS_RPC ')
  if(at<0)return
  const reply=JSON.parse(line.slice(at+8)),call=pending.get(reply.id)
  if(!call)return
  pending.delete(reply.id)
  reply.error ? call.reject(new Error(reply.error)) : call.resolve(reply.result)
})
rust.once('exit',code=>{
  if(code!==0 || !started || pending.size){const e=new Error('SQLite service failed: '+diagnostics.join(''));readyReject(e);for(const call of pending.values())call.reject(e)}
})
const rpc=(cmd,args={})=>new Promise((resolve,reject)=>{
  const id=++serial;pending.set(id,{resolve,reject});rust.stdin.write(JSON.stringify({id,cmd,args})+'\n')
})
const server=await createServer({root,configFile:false,logLevel:'error',server:{host:'127.0.0.1',port:0,hmr:false,watch:null}})
let browser
try {
  await ready;await server.listen()
  browser=await chromium.launch({...(process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH ? {executablePath:process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH}:{channel:'msedge'}),headless:true})
  const page=await browser.newPage({viewport:{width:1320,height:840}})
  page.setDefaultTimeout(20000)
  const errors=[];page.on('pageerror',e=>errors.push(e.message))
  await page.exposeFunction('sqliteInvoke',rpc)
  await page.addInitScript(()=>{
    let counter=0;const callbacks=new Map()
    window.__TAURI_INTERNALS__={transformCallback(fn){const id=++counter;callbacks.set(id,fn);return id},unregisterCallback(id){callbacks.delete(id)},
      async invoke(cmd,args={}){
        if(cmd==='plugin:event|listen')return 1
        if(cmd==='mark_editor_ready')return
        if(cmd==='change_annotation')window.reviewCalls?.push(args)
        const result=await window.sqliteInvoke(cmd,args)
        // Damage only the transport response after the real transaction.
        if(cmd==='change_annotation' && window.wrongId){
          const id=window.wrongId
          window.wrongId=undefined
          return {...result,id}
        }
        if(cmd==='list_annotations' && window.loseRead){
          window.loseRead=false
          throw 'PROJECT_BUSY'
        }
        return result
      }}
  })
  const button=name=>page.getByRole('button',{name,exact:true})
  const body=page.getByRole('textbox',{name:'正文',exact:true})
  const panel=page.getByRole('dialog',{name:'书签与批注',exact:true})
  const inPanel=name=>panel.getByRole('button',{name,exact:true})
  const openProject=async()=>{await page.getByRole('button',{name:/^合成批注项目 /}).click();await body.waitFor();await button('第一章').click();await page.waitForFunction(()=>document.querySelector('textarea[aria-label="正文"]')?.value.includes('回声'))}
  await page.goto(server.resolvedUrls.local[0]);await openProject()
  await body.evaluate(el=>{el.focus();el.setSelectionRange(4,6)})
  await button('书签与批注').click();await panel.waitFor();assert.equal(await panel.locator('.an-target p').innerText(),'回声')
  await inPanel('添加书签').click();await panel.getByRole('status').filter({hasText:'已添加书签'}).waitFor()
  await inPanel('添加批注').click()
  await panel.getByRole('textbox',{name:'批注内容',exact:true}).fill('需要核对的合成批注')
  await inPanel('保存批注').click();await panel.getByRole('status').filter({hasText:'已添加批注'}).waitFor()
  await inPanel('关闭书签与批注').click()
  await rpc('reopen_database');await page.reload();await openProject()
  await button('书签与批注').click();await panel.getByText('需要核对的合成批注',{exact:true}).first().waitFor()
  assert.equal(await panel.locator('.an-list > button').count(),2)
  await inPanel('关闭书签与批注').click()
  await body.fill('X🌊甲\n回声\n尾X');await page.keyboard.press('Control+s')
  await page.locator('.save-state.clean').waitFor()
  let project=await rpc('snapshot'),work=project.works[0]
  let rows=await rpc('list_annotations',{projectId:project.id,workId:work.id,documentId:work.documentId,expectedRevision:work.revision})
  assert.ok(rows.every(r=>r.start===5),JSON.stringify({rows,work}))
  await button('视图').click();await page.getByRole('menuitem',{name:'跨章节查找与替换',exact:true}).click()
  const search=page.getByRole('dialog',{name:'跨章节查找与替换',exact:true})
  await search.getByRole('textbox',{name:'跨章查找内容'}).fill('X')
  await search.getByRole('textbox',{name:'跨章替换内容'}).fill('长长')
  await search.getByRole('button',{name:'查找并预览'}).click()
  await search.getByRole('button',{name:'选择全部命中章节'}).click()
  await search.getByRole('button',{name:'替换所选章节…',exact:true}).click()
  await search.getByRole('checkbox',{name:'我确认替换所选章节的全部命中，包括未查看的结果。',exact:true}).check()
  await search.getByRole('button',{name:'确认替换 3 处',exact:true}).click()
  await search.getByText('替换完成，请重新查找核对。',{exact:true}).waitFor()
  await search.getByRole('button',{name:'关闭',exact:true}).click()
  await rpc('reopen_database');await page.reload();await openProject()
  await button('书签与批注').click();await panel.locator('.an-list > button').first().waitFor()
  project=await rpc('snapshot');work=project.works[0]
  rows=await rpc('list_annotations',{projectId:project.id,workId:work.id,documentId:work.documentId,expectedRevision:work.revision})
  assert.equal(rows.length,2);assert.ok(rows.every(r=>r.start===6 && r.quote==='回声'))
  assert.ok(rows.some(r=>r.body==='需要核对的合成批注'))
  await inPanel('关闭书签与批注').click()

  const scope={workId:work.id,documentId:work.documentId,expectedRevision:work.revision}
  const marks=()=>rpc('list_annotations',{projectId:project.id,...scope})
  const seed=(chapter,quote,kind='logic_issue')=>{
    const start=chapter.text.replace(/\r\n?/g,'\n').indexOf(quote)
    assert.ok(start>=0)
    return rpc('change_annotation',{projectId:project.id,request:{...scope,commandId:randomUUID(),
      action:{op:'create',kind,body:'核对潮位',target:{chapterId:chapter.id,start,quote}}}})
  }
  // Identical descriptions, including a different category at the same anchor.
  const first=await seed(work.chapters[0],'回声')
  const other=await seed(work.chapters[0],'回声','narrative_issue')
  const last=await seed(work.chapters[1],'另一章')
  const detail=panel.getByRole('region',{name:'标记详情',exact:true})
  const selected=()=>detail.getAttribute('data-entity-id')
  const filter=async()=>{
    await button('书签与批注').click()
    await panel.locator('.an-list > button').first().waitFor()
    await panel.getByLabel('搜索标记',{exact:true}).fill('潮位')
    await inPanel('全部 3').waitFor()
    await panel.getByLabel('筛选批注类别',{exact:true}).selectOption('logic_issue')
    await inPanel('全部 2').waitFor()
  }
  await filter()
  await inPanel('本章').click()
  await inPanel('未处理 1').click()
  assert.equal(await selected(),first.id)
  assert.ok(await inPanel('下一条').isDisabled())
  await inPanel('全书').click()
  await inPanel('未处理 2').waitFor()
  assert.equal(await selected(),first.id)
  await page.evaluate(id=>{window.wrongId=id;window.reviewCalls=[]},last.id)
  await inPanel('标为解决').click()
  await panel.getByRole('alert').filter({hasText:'回执'}).waitFor()
  assert.equal(await selected(),first.id)
  assert.ok(await inPanel('下一条').isDisabled())
  assert.ok(await inPanel('标为解决').isDisabled())
  assert.equal(await panel.getByText('已标为解决',{exact:true}).count(),0)
  assert.equal((await marks()).find(r=>r.id===first.id).status,'resolved')
  await page.evaluate(()=>{window.loseRead=true})
  await inPanel('重试原操作').click()
  await panel.getByRole('alert').filter({hasText:'项目正在使用中'}).waitFor()
  assert.equal(await selected(),first.id)
  await inPanel('重试原操作').click()
  await panel.getByText('已选中下一条。',{exact:true}).waitFor()
  await panel.getByText('批注已解决 1 / 2',{exact:true}).waitFor()
  assert.equal(await selected(),last.id)
  const attempts=await page.evaluate(()=>window.reviewCalls)
  assert.ok(attempts.length>=2)
  for(const attempt of attempts)assert.deepEqual(attempt,attempts[0])
  assert.deepEqual(attempts[0].request.action,{op:'setStatus',...first,status:'resolved'})
  await inPanel('标为解决').click()
  await panel.getByText('当前筛选下的批注已全部解决',{exact:true}).waitFor()
  await panel.getByText('批注已解决 2 / 2',{exact:true}).waitFor()
  assert.equal(await selected(),null)
  // The completion button disappears. Continue from the newly selected
  // annotation without clicking to recover focus.
  await inPanel('查看已解决批注').press('Enter')
  assert.equal(await selected(),first.id)
  await page.keyboard.press('ArrowDown')
  assert.equal(await selected(),last.id)
  await page.keyboard.press('Alt+ArrowUp')
  assert.equal(await selected(),first.id)
  await page.keyboard.press('Control+f')
  assert.ok(await panel.getByLabel('搜索标记',{exact:true}).evaluate(el=>document.activeElement===el))
  await inPanel('关闭书签与批注').click()
  await rpc('reopen_database');await page.reload();await openProject()
  const final=await marks()
  assert.equal(final.length,5)
  for(const id of [first.id,last.id]){
    const mark=final.find(row=>row.id===id)
    assert.equal(mark.status,'resolved')
    assert.equal(mark.version,2)
  }
  for(const id of [other.id,...rows.map(row=>row.id)])assert.equal(final.find(row=>row.id===id).status,'open')
  await filter()
  await inPanel('已解决 2').click()
  await inPanel('下一条').press('Enter')
  assert.equal(await selected(),last.id)
  await page.keyboard.press('ArrowUp')
  assert.equal(await selected(),first.id)
  await inPanel('下一条').click()
  await inPanel('上一条').click()
  await page.keyboard.press('Alt+ArrowDown')
  assert.equal(await selected(),last.id)
  await inPanel('定位原文').click()
  await page.waitForFunction(id=>{
    const t=document.querySelector('textarea[aria-label="正文"]')
    return t?.dataset.document===id && document.activeElement===t && t.value.slice(t.selectionStart,t.selectionEnd)==='另一章'
  },work.chapters[1].id)
  assert.ok(!JSON.stringify(await page.evaluate(()=>({...localStorage}))).includes('需要核对'))
  assert.ok(!JSON.stringify(await page.evaluate(()=>({...localStorage}))).includes('核对潮位'))
  assert.deepEqual(errors,[])
  console.log('Review passed: filtered manuscript order, mismatched acknowledgement, lost read, same-command replay, third reopen and exact chapter selection')
  console.log('SQLite + React passed: bookmark/note create, database reopen, ordinary save and cross-chapter replacement anchor adjustment, second reopen, no manuscript/notes in browser preferences')
} finally {
  await browser?.close();await server.close()
  if(rust.exitCode===null){await rpc('quit').catch(()=>{});rust.stdin.end()}
}
