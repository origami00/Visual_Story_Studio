// Browser-only interaction check. No project path, profile data or Tauri process.
// Run from apps/desktop: node tests/reader-annotations.mjs [new evidence directory]
import { strict as assert } from 'node:assert'
import { mkdir } from 'node:fs/promises'
import { resolve } from 'node:path'
import { chromium } from 'playwright'
import { build } from 'vite'

const output = process.argv[2] ? resolve(process.argv[2]) : undefined
if (output) await mkdir(output)
const fixture = String.raw`
  import React from 'react'
  import { createRoot } from 'react-dom/client'
  import { AnnotationPanel } from '/src/reader/AnnotationPanel'
  import { revealSelection } from '/src/reader/destinations'
  import { useAnnotations } from '/src/reader/useAnnotations'
  import { useWriter } from '/src/useWriter'
  import { Manuscript } from '/src/Manuscript'
  import { editorText } from '/src/lineEndings'
  import { native } from '/src/native'
  import { historyApi } from '/src/historyApi'
  import '/src/studio.css'
  import '/src/manuscript.css'

  const root = createRoot(document.querySelector('#root'))
  const chapter = { id:'first',title:'同名章',archived:false,text:'🌊甲\r\n回声\r退潮\n\n暮色',updatedAt:1 }
  const second = { ...chapter, id:'second',text:'远方' }
  const archive = { ...chapter,id:'archive',archived:true }
  const work = { id:'book',documentId:'doc',title:'蓝潮',revision:2,chapters:[chapter,archive,second] }
  const area = document.querySelector('textarea')
  area.value = chapter.text
  let rows = []
  let last
  window.requests = []
  window.guard = false
  window.__TAURI_INTERNALS__ = {
    async invoke(name, input) {
      if (name === 'list_annotations') {
        window.scope = input
        if (window.failRead) { window.failRead = false; throw '项目暂时不可读' }
        return structuredClone(rows)
      }
      if (name !== 'change_annotation') throw Error('Unexpected call ' + name)
      window.requests.push(input)
      const { commandId, action:a } = input.request
      if (last?.commandId === commandId) return last.result
      let row = rows.find(r => r.id === a.id)
      if (a.op === 'create') {
        row = {id:'mark-'+rows.length,version:0,kind:a.kind,status:'open',body:a.body,
          readOnly:false,archived:false,updatedAt:1,...a.target}
        rows.unshift(row)
      } else {
        if (a.version !== row.version) throw '版本冲突'
        if (a.op === 'edit') row.body=a.body
        else if (a.op === 'setStatus') row.status=a.status
        else if (a.op === 'reattach') Object.assign(row,a.target)
        else throw Error('Unsupported edit')
      }
      last = {commandId,result:{id:row.id,version:++row.version}}
      if (window.failWrite) {window.failWrite=false;throw '上次保存结果未知'}
      const result=last.result
      if (window.holdChange) {
        window.holdChange=false
        await new Promise(resolve=>{window.releaseChange=resolve})
      }
      return result
    }
  }
  window.orphan = () => { rows[0].start = null }
  window.seed = (count,title='校阅') => {
    last=undefined
    rows=Array.from({length:count},(_,i)=>{
      const ch=i<count-3 ? chapter : i===count-1 ? archive : second
      const code=String(i).padStart(5,'0')
      return {id:'row-'+code,version:1,kind:i===count-2?'bookmark':'logic_issue',status:'open',
        body:title+' '+code,updatedAt:i+1,readOnly:ch.archived,archived:ch.archived,chapterId:ch.id,
        start:ch===second?0:4,quote:ch===second?'远方':'回声'}
    }).reverse()
  }
  window.show = (start=4,end=6,patch={}) => {
    const close=()=>root.render(null)
    root.render(<React.StrictMode><AnnotationPanel projectId="project" work={{...work,...patch}}
      chapterId={chapter.id} selection={{start,end}} onGuard={busy=>{window.guard=busy}}
      onClose={close} onLocate={target=>{
        close()
        requestAnimationFrame(()=>{window.located=revealSelection(area,target)})
      }}/></React.StrictMode>)
  }
  window.show()

  // The second flow exercises the real writer, autosave queue and textarea.
  // Fake only external desktop calls, never the writer's transition methods.
  function BoundWriter() {
    const writer=useWriter()
    const tool=useAnnotations(writer,()=>{window.activated=true},writer.markHistoryDialog)
    React.useEffect(()=>{
      if (writer.ready) void writer.open(async()=>({id:'project',title:'试写',path:'',works:[work]}))
    },[writer.ready])
    if (!writer.chapter) return null
    return <div style={{display:'flex',flexDirection:'column',height:450}}>
      <button id="launch" onClick={tool.open}>书签与批注</button>
      <button id="suggest" onClick={()=>tool.openSuggestion('核对选中的用词。')}>转为修改建议</button>
      <output id="save">{writer.saving.status}</output>
      <Manuscript key={writer.view} id={writer.chapter.id} view={writer.view} field={writer.field}
        value={editorText(writer.chapter.text)} onChange={writer.change}
        onComposition={writer.composition} onCursor={()=>{}} fontSize={18}/>
      {tool.dialog}
    </div>
  }
  window.startWriter=()=>{
    area.parentElement.remove()
    native.protectWindow=async fn=>{window.tryClose=fn;return ()=>{}}
    native.list=async()=>[]
    native.save=async(_p,_d,_c,text,rev)=>{
      if (!window.allowSave) throw 'PROJECT_BUSY'
      if (window.holdSave) await new Promise(resolve=>{window.releaseSave=resolve})
      window.stored=text
      return rev+1
    }
    native.closeReady=async()=>{window.destroyed=true}
    native.checkReceipt=async()=>false
    historyApi.candidate=async()=>null
    historyApi.stage=async()=>{}
    second.text='新一行\n'.repeat(180)+'远方'
    rows=[{id:'remote-mark',chapterId:second.id,kind:'bookmark',status:'open',version:1,
      body:'',quote:'远方',start:second.text.length-2,archived:false,readOnly:false,updatedAt:1}]
    window.scope=undefined
    root.render(<BoundWriter/>)
  }
`

const plugin = {
  name: 'reader-synthetic',
  resolveId(id) { if (id === 'reader-test') return '\0reader-test.jsx' },
  load(id) { if (id === '\0reader-test.jsx') return fixture },
}
const assets = await build({
  configFile:false,logLevel:'error',plugins:[plugin],
  build:{write:false,minify:false,rolldownOptions:{input:'reader-test'}},
})
const code = assets.output.find(item=>item.type==='chunk' && item.isEntry).code
const css = assets.output.filter(item=>item.fileName.endsWith('.css')).map(item=>item.source).join('\n')
const browser = await chromium.launch({...(process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH ? {executablePath:process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH} : {channel:'msedge'}),headless:true,timeout:90000})
const errors = []
try {
  const page = await browser.newPage({viewport:{width:1060,height:690}})
  page.setDefaultTimeout(16000)
  page.on('pageerror',e=>{errors.push(e.message); console.error(e.message)})
  await page.route('**/*', route => {
    if (route.request().url() === 'http://127.0.0.1/reader') return route.fulfill({
      contentType:'text/html; charset=utf-8',
      body:'<!doctype html><html lang="zh-CN"><meta charset="utf-8"><body class="studio"><div class="manuscript" style="font-size:18px"><textarea class="prose" data-document="first"></textarea><div class="prose mirror"></div></div><div id="root"></div></body></html>',
    })
    errors.push('Unexpected external request')
    return route.abort()
  })
  await page.goto('http://127.0.0.1/reader')
  await page.addStyleTag({content:css})
  await page.addScriptTag({content:code,type:'module'})
  const dialog = page.getByRole('dialog',{name:'书签与批注'})
  const button = name => dialog.getByRole('button',{name,exact:true})
  async function checkFooter() {
    const layout = await dialog.evaluate(el => {
      const bounds=el.getBoundingClientRect()
      const footer=el.querySelector('.an-foot')
      const rect=footer.getBoundingClientRect()
      const controls=[...footer.querySelectorAll('button,input,span,label')]
      const clipped=controls.filter(item=>{
        const b=item.getBoundingClientRect()
        return b.bottom>bounds.bottom || b.top<bounds.top ||
          b.left<bounds.left || b.right>bounds.right || b.bottom>rect.bottom+1
      })
      return { clipped:clipped.map(item=>item.tagName), overflow:el.scrollWidth>el.clientWidth,
        bottomSpace:Math.floor(bounds.bottom-footer.querySelector('button:last-child').getBoundingClientRect().bottom) }
    })
    assert.deepEqual(layout.clipped,[],JSON.stringify(layout))
    assert.equal(layout.overflow,false)
    assert.ok(layout.bottomSpace>2,JSON.stringify(layout))
  }
  await dialog.waitFor()
  await checkFooter()
  await button('添加书签').click()
  await dialog.getByText('已添加书签',{exact:true}).waitFor()
  const [saved] = await page.evaluate(()=>window.requests)
  assert.deepEqual(await page.evaluate(()=>window.scope),
    {projectId:'project',workId:'book',documentId:'doc',expectedRevision:2})
  assert.equal(saved.projectId,'project')
  assert.deepEqual(saved.request.action,{op:'create',kind:'bookmark',body:'',
    target:{chapterId:'first',start:4,quote:'回声'}})
  await button('定位原文').click()
  await page.waitForFunction(()=>window.located)
  assert.deepEqual(await page.locator('textarea.prose').evaluate(t=>[t.selectionStart,t.selectionEnd,t.value]),
    [4,6,'🌊甲\n回声\n退潮\n\n暮色'])
  await page.evaluate(()=>{window.failWrite=true; window.show()})
  await button('添加批注').click()
  const field = dialog.getByLabel('批注内容')
  await field.fill('潮汐变化是否合理？')
  await page.keyboard.press('Escape')
  await button('继续编辑').click()
  assert.equal(await field.inputValue(),'潮汐变化是否合理？')
  assert.equal(await page.evaluate(()=>window.guard),true)
  await button('保存批注').click()
  await dialog.getByText('上次保存结果未知',{exact:true}).waitFor()
  await button('保存批注').click()
  await dialog.getByText('已添加批注',{exact:true}).waitFor()
  const reqs = await page.evaluate(()=>window.requests)
  assert.equal(reqs.length,3)
  assert.deepEqual(reqs[1],reqs[2])
  assert.equal(await page.evaluate(()=>window.guard),false)
  assert.equal(await dialog.getByRole('group',{name:'标记列表'}).getByRole('button').count(),2)
  await button('编辑').click()
  await field.fill('修订潮位')
  await button('保存批注').click()
  await dialog.getByText('已更新批注',{exact:true}).waitFor()
  await button('标为解决').click()
  await button('重新打开').click()
  await button('收起').click()
  await button('重新打开').click()
  await dialog.getByText('已重新打开',{exact:true}).waitFor()
  await button('关闭书签与批注').click()
  await dialog.waitFor({state:'detached'})
  await page.evaluate(()=>{window.orphan();window.show(7,9)})
  await dialog.getByText('待重新定位',{exact:true}).waitFor()
  await dialog.getByLabel('筛选标记',{exact:true}).selectOption('lost')
  assert.ok(await button('定位原文').isDisabled())
  await button('重新定位').click()
  await button('确认关联').click()
  await dialog.getByText('已重新定位',{exact:true}).waitFor()
  assert.equal(await dialog.locator('blockquote').first().innerText(),'退潮')
  assert.equal(await dialog.locator('.an-body').innerText(),'修订潮位')
  await button('恢复原筛选').waitFor()
  await checkFooter()
  if (output) await page.screenshot({path:resolve(output,'annotations.png')})
  await page.setViewportSize({width:540,height:640})
  await page.evaluate(()=>document.body.setAttribute('data-theme','light'))
  await dialog.getByLabel('搜索标记').fill('修订')
  assert.equal(await dialog.getByRole('group',{name:'标记列表'}).getByRole('button').count(),1)
  await checkFooter()
  if (output) await page.screenshot({path:resolve(output,'annotations-narrow.png')})
  await dialog.getByLabel('段落编号').fill('4')
  await button('跳转').click()
  await page.waitForFunction(()=>document.querySelector('textarea.prose').selectionStart===11)
  assert.deepEqual(await page.locator('textarea.prose').evaluate(t=>[t.selectionStart,t.selectionEnd]),[11,13])
  await page.evaluate(()=>{window.failRead=true;window.show()})
  await dialog.getByText('项目暂时不可读',{exact:true}).waitFor()
  await checkFooter()
  assert.ok(await button('添加书签').isDisabled())
  await button('刷新').click()
  await button('定位原文').waitFor()
  await button('关闭书签与批注').click()
  await dialog.waitFor({state:'detached'})
  assert.equal(await page.evaluate(()=>window.guard),false)

  // Deliberately reverse recency order. Only a single page of the 10,000
  // records can be mounted, and all remain reachable with the keyboard.
  const list=dialog.getByRole('group',{name:'标记列表'})
  const selected=()=>dialog.locator('.an-detail').getAttribute('data-entity-id')
  const search=dialog.getByLabel('搜索标记',{exact:true})
  const category=dialog.getByLabel('筛选批注类别',{exact:true})
  await page.setViewportSize({width:750,height:520})
  await page.evaluate(()=>{window.seed(10000);window.show()})
  await button('全部 10000').waitFor()
  assert.equal(await selected(),'row-00000')
  assert.ok(await button('添加批注').isDisabled())
  assert.ok(await button('添加书签').isDisabled())
  assert.ok(await list.getByRole('button').count()<=60)
  await list.getByRole('button').first().focus()
  await page.keyboard.press('PageDown')
  assert.equal(await selected(),'row-00060')
  await page.keyboard.press('ArrowUp')
  assert.equal(await selected(),'row-00059')
  await button('下一页').click()
  assert.equal(await selected(),'row-00060')
  await button('上一页').click()
  assert.equal(await selected(),'row-00000')
  await page.keyboard.press('End')
  assert.equal(await selected(),'row-09999')
  assert.ok(await button('定位原文').isDisabled())
  assert.equal(await button('标为解决').count(),0)
  await dialog.getByText('章节已归档，请先恢复章节。',{exact:true}).waitFor()
  await page.keyboard.press('Alt+ArrowUp')
  assert.equal(await selected(),'row-09998')
  await page.keyboard.press('Home')
  assert.equal(await selected(),'row-00000')
  await page.keyboard.press('Control+f')
  assert.ok(await search.evaluate(el=>document.activeElement===el))
  await search.fill('校阅 09997')
  assert.ok(await search.evaluate(el=>document.activeElement===el))
  assert.equal(await selected(),'row-09997')
  await button('本章').click()
  assert.equal(await selected(),null)
  await button('全书').click()
  assert.equal(await selected(),'row-09997')
  await button('重置筛选').click()
  await button('本章').click()
  await button('未处理 9997').click()
  await checkFooter()
  assert.ok(await dialog.locator('.an-actions').evaluate(el=>{
    const bounds=el.closest('.an-detail').getBoundingClientRect(), actions=el.getBoundingClientRect()
    return actions.top>=bounds.top && actions.bottom<=bounds.bottom
  }),'a short note should expose the action row without scrolling')
  if (output) await page.screenshot({path:resolve(output,'annotation-review-large.png')})
  await list.getByRole('button').first().focus()
  await page.keyboard.press('End')
  assert.equal(await selected(),'row-09996')
  await button('标为解决').click()
  await dialog.getByText('已回到首条。',{exact:true}).waitFor()
  assert.equal(await selected(),'row-00000')
  await dialog.getByText('批注已解决 1 / 9997',{exact:true}).waitFor()
  await page.setViewportSize({width:540,height:640})
  await checkFooter()
  await button('关闭书签与批注').click()
  await dialog.waitFor({state:'detached'})

  // The creation result is outside every filter. Show that exact row, then
  // restore the original search and its empty selection.
  await page.evaluate(()=>{window.seed(6);window.show()})
  await button('全部 6').waitFor()
  await button('本章').click()
  await category.selectOption('logic_issue')
  await button('未处理 3').click()
  await search.fill('无此项')
  assert.equal(await selected(),null)
  await button('添加批注').click()
  await field.fill('新建校阅记录')
  const beforeIme=await page.evaluate(()=>window.requests.length)
  await field.dispatchEvent('compositionstart')
  await button('保存批注').click()
  assert.equal(await page.evaluate(()=>window.requests.length),beforeIme)
  await field.dispatchEvent('compositionend')
  await button('保存批注').click()
  await dialog.getByText('已添加批注',{exact:true}).waitFor()
  assert.equal(await selected(),'mark-6')
  assert.equal(await dialog.locator('.an-body').innerText(),'新建校阅记录')
  await button('恢复原筛选').press('Enter')
  assert.equal(await selected(),null)
  await page.keyboard.press('Control+f')
  assert.ok(await search.evaluate(el=>document.activeElement===el))
  assert.equal(await category.inputValue(),'logic_issue')
  assert.equal(await search.inputValue(),'无此项')
  assert.equal(await button('本章').getAttribute('aria-pressed'),'true')
  assert.equal(await button('未处理 0').getAttribute('aria-pressed'),'true')
  await button('查看全部标记').press('Enter')
  const firstVisible=await selected()
  assert.ok(firstVisible)
  await page.keyboard.press('ArrowDown')
  assert.notEqual(await selected(),firstVisible)
  await page.keyboard.press('Home')
  await button('编辑').click()
  await field.fill('尚未提交')
  await page.evaluate(()=>window.show(4,6,{revision:3}))
  await dialog.getByRole('alert').filter({hasText:'正文版本已变化'}).waitFor()
  assert.equal(await field.inputValue(),'尚未提交')
  assert.ok(await button('保存批注').isDisabled())
  await button('关闭书签与批注').click()
  await button('放弃修改').click()
  await dialog.waitFor({state:'detached'})

  // An old response may arrive after a new binding reuses the exact same
  // chapter and mark IDs. It must never unlock, refresh or mutate that document.
  await page.evaluate(()=>{window.seed(6,'原稿');window.holdChange=true;window.show()})
  await button('标为解决').click()
  await page.waitForFunction(()=>!!window.releaseChange)
  assert.equal(await page.evaluate(()=>window.guard),true)
  await page.evaluate(()=>{window.seed(6,'另一文稿');window.show(4,6,{documentId:'doc-b'})})
  await dialog.locator('.an-body').filter({hasText:'另一文稿 00000'}).waitFor()
  await page.evaluate(async()=>{window.releaseChange();await new Promise(requestAnimationFrame)})
  assert.equal(await page.evaluate(()=>window.scope.documentId),'doc-b')
  assert.equal(await dialog.getByText('已标为解决',{exact:true}).count(),0)
  assert.equal(await selected(),'row-00000')
  await button('标为解决').click()
  await dialog.getByText('已标为解决',{exact:true}).waitFor()
  const [oldCall,newCall]=await page.evaluate(()=>window.requests.slice(-2).map(call=>call.request))
  assert.equal(oldCall.documentId,'doc')
  assert.equal(newCall.documentId,'doc-b')
  assert.notEqual(oldCall.commandId,newCall.commandId)
  await button('关闭书签与批注').click()
  await dialog.waitFor({state:'detached'})
  console.log('Review passed: 10,000 marks, bounded list, keyboard, archive, equal titles, hidden creation, changed revision and late response')

  await page.evaluate(()=>window.startWriter())
  const manuscript = page.getByRole('textbox',{name:'正文',exact:true})
  const open = page.locator('#launch')
  const suggest = page.locator('#suggest')
  await manuscript.waitFor()
  await manuscript.evaluate(t=>t.setSelectionRange(4,4))
  await suggest.click()
  await manuscript.evaluate(t=>t.setSelectionRange(1,2)) // Inside the first surrogate pair.
  await suggest.click()
  await manuscript.evaluate(t=>t.setSelectionRange(4,6))
  await manuscript.dispatchEvent('compositionstart')
  await suggest.click()
  await open.click()
  assert.equal(await dialog.count(),0)
  assert.equal(await page.evaluate(()=>window.scope),undefined)
  await manuscript.dispatchEvent('compositionend')
  await manuscript.fill('新写的一行\n记号')
  await open.click()
  await page.waitForFunction(()=>document.querySelector('#save').textContent==='error')
  assert.equal(await dialog.count(),0)
  assert.equal(await manuscript.inputValue(),'新写的一行\n记号')
  await page.evaluate(()=>{window.allowSave=true})
  await open.click()
  await button('定位原文').waitFor()
  assert.equal(await page.evaluate(()=>window.scope.expectedRevision),3)
  assert.equal(await page.evaluate(()=>window.stored.replace(/\r\n?/g,'\n')),'新写的一行\n记号')
  await button('添加批注').click()
  await field.fill('未提交的修改')
  await page.evaluate(()=>window.tryClose())
  assert.equal(await field.inputValue(),'未提交的修改')
  assert.equal(await page.evaluate(()=>!!window.destroyed),false)
  await button('取消').click()
  await button('放弃修改').click()
  await button('定位原文').click()
  await page.waitForFunction(()=>{
    const t=document.querySelector('textarea.prose')
    return t.dataset.document==='second' && t.value.slice(t.selectionStart,t.selectionEnd)==='远方'
  })
  assert.equal(await page.evaluate(()=>window.activated),true)
  assert.ok(await manuscript.evaluate(t=>t.scrollTop>0 && document.activeElement===t))
  const beforeSuggestion = await page.evaluate(()=>window.requests.length)
  const selection = await manuscript.evaluate(t=>({start:t.selectionStart,end:t.selectionEnd}))
  await suggest.click()
  assert.equal(await field.inputValue(),'核对选中的用词。')
  assert.equal(await dialog.getByLabel('批注类别',{exact:true}).inputValue(),'revision_request')
  assert.equal(await dialog.locator('blockquote').innerText(),'远方')
  await page.evaluate(()=>window.tryClose())
  assert.equal(await page.evaluate(()=>!!window.destroyed),false)
  await page.keyboard.press('Escape')
  await button('继续编辑').click()
  assert.equal(await field.inputValue(),'核对选中的用词。')
  await button('关闭书签与批注').click()
  await button('放弃修改').click()
  await dialog.waitFor({state:'detached'})
  assert.equal(await page.evaluate(()=>window.requests.length),beforeSuggestion)
  await manuscript.evaluate((t,s)=>t.setSelectionRange(s.start,s.end),selection)
  await page.evaluate(()=>{window.failRead=true})
  await suggest.click()
  await dialog.getByText('项目暂时不可读',{exact:true}).waitFor()
  assert.ok(await button('保存批注').isDisabled())
  await button('刷新').click()
  await field.fill('保留当前表达。')
  await button('保存批注').click()
  await dialog.getByText('已添加批注',{exact:true}).waitFor()
  const suggestions = await page.evaluate(n=>window.requests.slice(n),beforeSuggestion)
  assert.equal(suggestions.length,1)
  assert.deepEqual(suggestions[0].request.action,{op:'create',kind:'revision_request',body:'保留当前表达。',
    target:{chapterId:'second',start:selection.start,quote:'远方'}})
  await button('关闭书签与批注').click()
  await dialog.waitFor({state:'detached'})
  await page.evaluate(()=>{window.holdSave=true})
  await manuscript.fill('远方在远方')
  await manuscript.evaluate(t=>t.setSelectionRange(0,2))
  await suggest.click()
  await page.waitForFunction(()=>!!window.releaseSave)
  await manuscript.evaluate(t=>{t.setSelectionRange(3,5);window.releaseSave()})
  await page.waitForFunction(()=>window.stored==='远方在远方' && !document.querySelector('textarea.prose').readOnly)
  assert.equal(await dialog.count(),0,'a different occurrence was selected during the save')
  assert.equal(await page.evaluate(()=>window.requests.length),beforeSuggestion+1)
  assert.deepEqual(errors,[])
  console.log('Suggestions passed: explicit selection, IME, no automatic change, discard, failed read, edited note and exact chapter')
  console.log('Writer passed: composition guard, failed save, successful retry, close guard, guarded switch, reveal')
  console.log('Browser UI interactions passed: bookmark, note, guarded close, retry, edit, resolve, dismiss, reopen, relink, filter, paragraph, failed read, footer fully visible, no external requests')
} finally {
  await browser.close()
}
