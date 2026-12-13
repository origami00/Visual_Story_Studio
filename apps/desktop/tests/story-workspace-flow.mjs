// Full Studio + actual frontend invoke adapters, with a synthetic in-memory IPC
// responder. This does not claim native Tauri, NTFS or Windows event coverage.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { build } from 'vite'
import { chromium } from 'playwright'

const projectId=randomUUID(),workId=randomUUID(),documentId=randomUUID(),chapterId=randomUUID(),templateId=randomUUID(),levelId=randomUUID()
const node=(title,order)=>({id:randomUUID(),title,order,parentId:null,levelId,archived:false,archiveRootId:null,revision:1,
  summary:'原始摘要',notes:'原始备注',attributes:{'保留属性':'𠮷'},primaryVariantId:null})
const project={id:projectId,title:'合成故事工程',path:'synthetic-only',works:[{id:workId,documentId,title:'合成作品',sectioned:false,revision:1,updatedAt:1,
  chapters:[{id:chapterId,title:'第一章',text:'独立正文原稿',archived:false,updatedAt:1}]}]}
const view={workId,revision:1,documentId,documentRevision:1,templateId,sceneAvailable:true,selectedId:null,links:[],history:[],
  templates:[{id:templateId,name:'场景模板',description:'',version:1,levels:[{id:levelId,index:1,name:'场',kind:'terminal',allowChildren:false}]}],
  nodes:[node('开场',0),node('回收场',1)]}
const {output}=await build({configFile:false,envDir:false,publicDir:false,logLevel:'warn',build:{write:false,minify:false,assetsInlineLimit:1e9,
  cssCodeSplit:false,rolldownOptions:{input:'src/main.tsx',output:{format:'esm',codeSplitting:false}}}})
let browser,page
try {
  browser=await chromium.launch({headless:true,executablePath:process.env.VSS_STORY_BROWSER})
  page=await browser.newPage({viewport:{width:1250,height:800}})
  const errors=[]
  page.on('pageerror',error=>errors.push(error.message))
  await page.route('**/*',route=>route.fulfill({contentType:'text/html',body:'<!doctype html><html><meta charset="utf-8"><div id="root"></div></html>'}))
  await page.goto('https://synthetic-story.test')
  await page.evaluate(({project,view})=>{
    const callbacks=new Map();let callbackId=0
    const state=window.__storyTest={project,view,calls:[],closeCount:0,failNext:false,closeHandler:0,emitClose:()=>callbacks.get(state.closeHandler)?.({event:'vss:close-requested',id:1,payload:null})}
    const copy=value=>structuredClone(value)
    window.__TAURI_INTERNALS__={
      transformCallback:callback=>{callbacks.set(++callbackId,callback);return callbackId},
      unregisterCallback:id=>callbacks.delete(id),
      invoke:async(command,args={})=>{
        state.calls.push({command,args:copy(args)})
        if(command==='plugin:event|listen'){state.closeHandler=args.handler;return 1}
        if(['plugin:event|unlisten','mark_editor_ready','stage_checkpoint'].includes(command))return
        if(command==='undo_candidate')return null
        if(command==='list_projects')return [{id:project.id,title:project.title,path:project.path}]
        if(command==='open_recent')return copy(project)
        if(command==='history_list')return []
        if(command==='save_document'){
          const request=args.request,w=project.works[0]
          if(request.projectId!==project.id||request.documentId!==w.documentId||request.expectedRevision!==w.revision)throw new Error('合成版本冲突')
          w.chapters[0].text=request.text;w.revision++;state.view.documentRevision=w.revision;return w.revision
        }
        if(command==='read_story_usage')return {available:false,projectId:project.id,snapshot:'',revision:0,works:[],nodes:[],characters:[],events:[],eventWorkLinks:[],characterWorkLinks:[],presentations:[],sceneCharacters:[],incidentProfiles:[]}
        if(command==='structure_read')return copy(state.view)
        if(command==='structure_edit'){
          if(state.failNext){state.failNext=false;throw new Error('合成磁盘拒绝')}
          const {request}=args
          if(args.projectId!==project.id||request.workId!==state.view.workId||request.expectedRevision!==state.view.revision)throw new Error('合成版本冲突')
          const action=request.action
          if(action.kind==='update'){
            const node=state.view.nodes.find(n=>n.id===action.nodeId);Object.assign(node,action.data);node.revision++;state.view.selectedId=node.id
          }else if(action.kind==='scene'&&action.change.kind==='edit'){
            const c=action.change,node=state.view.nodes.find(n=>n.id===c.nodeId),{title,summary,status,...details}=c.fields
            if(c.revision!==node.revision)throw new Error('合成节点冲突')
            Object.assign(node,{title,summary,status,scene:{schema:'vss.scene.v1',...details,clues:node.scene?.clues??[]}});node.revision++;state.view.selectedId=node.id
          }else throw new Error('未配置的合成命令')
          state.view.revision++;return copy(state.view)
        }
        if(command==='request_exit'){state.emitClose();return}
        if(command==='confirm_close'){state.closeCount++;return}
        throw new Error('未配置的合成接口：'+command)
      },
    }
  },{project,view})
  for(const css of output.filter(f=>f.fileName.endsWith('.css')))await page.addStyleTag({content:css.source})
  await page.addScriptTag({type:'module',content:output.find(f=>f.type==='chunk'&&f.isEntry).code})
  page.setDefaultTimeout(12000)
  const button=name=>page.getByRole('button',{name,exact:true})
  const state=()=>page.evaluate(()=>({calls:window.__storyTest.calls,closeCount:window.__storyTest.closeCount,project:window.__storyTest.project,view:window.__storyTest.view}))
  await page.getByRole('button',{name:/合成故事工程/}).click()
  await page.getByLabel('正文',{exact:true}).fill('独立正文先保存\n𠮷字')
  await page.getByTestId('open-story').click()
  const workspace=page.getByRole('dialog',{name:'故事骨架',exact:true})
  await workspace.waitFor()
  let observed=await state()
  assert.equal(observed.project.works[0].chapters[0].text,'独立正文先保存\n𠮷字')
  assert.ok(observed.calls.findIndex(c=>c.command==='save_document')<observed.calls.findIndex(c=>c.command==='structure_read'))
  await button('编辑节点').click()
  const form=page.getByRole('dialog',{name:'编辑节点',exact:true})
  await form.getByLabel('节点名称').fill('保留未保存输入')
  await form.getByLabel('节点名称').dispatchEvent('compositionstart',{data:'合成组词'})
  await form.getByLabel('节点名称').press('Enter')
  await form.getByLabel('节点名称').press('Escape')
  assert.equal((await state()).calls.filter(c=>c.command==='structure_edit').length,0)
  assert.equal(await form.getByText('关闭后将丢弃本次修改。').count(),0)
  await form.getByLabel('节点名称').dispatchEvent('compositionend',{data:'合成组词'})
  await page.evaluate(()=>window.__storyTest.emitClose())
  assert.equal((await state()).closeCount,0)
  await form.press('Escape')
  await form.getByText('关闭后将丢弃本次修改。').waitFor()
  await button('继续编辑').click()
  assert.equal((await state()).calls.filter(c=>c.command==='structure_edit').length,0)
  assert.equal(await form.getByLabel('节点名称').inputValue(),'保留未保存输入')
  await page.evaluate(()=>{window.__storyTest.failNext=true})
  await button('保存节点').click()
  await form.getByRole('alert').filter({hasText:'合成磁盘拒绝'}).waitFor()
  const failed=(await state()).calls.filter(c=>c.command==='structure_edit').at(-1)
  assert.equal(await form.getByLabel('节点名称').inputValue(),'保留未保存输入')
  assert.equal(await button('重新读取').isDisabled(),true)
  await button('保存节点').click()
  await form.waitFor({state:'hidden'})
  observed=await state()
  assert.equal(observed.calls.filter(c=>c.command==='structure_edit').at(-1).args.request.commandId,failed.args.request.commandId)
  assert.equal(observed.view.nodes[0].notes,'原始备注')
  await workspace.getByRole('button',{name:'关闭',exact:true}).click()
  await workspace.waitFor({state:'hidden'})
  await page.getByTestId('open-story').click()
  await workspace.getByRole('heading',{name:'保留未保存输入'}).waitFor()
  console.log('PASS full Studio flush-before-open, node draft Escape protection, failure retry key and reopen')

  await button('场序').click()
  await page.getByLabel('场景层级',{exact:true}).selectOption(levelId)
  const summary=page.getByLabel('场景摘要',{exact:true})
  await summary.fill('真实适配器场景草稿\n\n𠮷')
  assert.equal(await workspace.getByRole('button',{name:'关闭',exact:true}).isDisabled(),true)
  assert.equal(await button('骨架').isDisabled(),true)
  await page.evaluate(()=>window.__storyTest.emitClose())
  assert.equal((await state()).closeCount,0)
  await page.evaluate(()=>{window.__storyTest.failNext=true})
  await button('保存场景').click()
  await page.getByRole('alert').filter({hasText:'合成磁盘拒绝'}).first().waitFor()
  assert.equal(await summary.inputValue(),'真实适配器场景草稿\n\n𠮷')
  const failedScene=(await state()).calls.filter(c=>c.command==='structure_edit').at(-1)
  await button('保存场景').click()
  await page.waitForFunction(()=>window.__storyTest.view.nodes[0].summary==='真实适配器场景草稿\n\n𠮷')
  await page.waitForFunction(()=>!document.querySelector('.structure-bar button:last-child').disabled)
  observed=await state()
  const sceneCall=observed.calls.filter(c=>c.command==='structure_edit').at(-1)
  assert.equal(sceneCall.args.request.commandId,failedScene.args.request.commandId)
  assert.equal(sceneCall.args.request.action.kind,'scene')
  assert.equal(sceneCall.args.request.action.sceneLevelId,levelId)
  assert.equal(observed.project.works[0].chapters[0].text,'独立正文先保存\n𠮷字')
  assert.deepEqual(observed.view.nodes[0].attributes,{'保留属性':'𠮷'})
  await page.setViewportSize({width:760,height:550})
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth>innerWidth),false)
  await workspace.getByRole('button',{name:'关闭',exact:true}).click()
  await workspace.waitFor({state:'hidden'})
  await page.getByTestId('open-story').click()
  await button('场序').click()
  await page.getByLabel('场景层级',{exact:true}).selectOption(levelId)
  assert.equal(await page.getByLabel('场景摘要',{exact:true}).inputValue(),'真实适配器场景草稿\n\n𠮷')
  await workspace.getByRole('button',{name:'关闭',exact:true}).click()
  await workspace.waitFor({state:'hidden'})
  await page.evaluate(()=>window.__storyTest.emitClose())
  await page.waitForFunction(()=>window.__storyTest.closeCount===1)
  assert.deepEqual(errors,[])
  console.log('PASS full Studio scene adapter, guarded mode/close routing, immutable prose, retry, narrow viewport and released close guard')
}catch(error){console.error({screen:await page?.locator('body').innerText().catch(()=>'(closed)'),calls:await page?.evaluate(()=>window.__storyTest?.calls)});throw error}finally{await browser?.close()}
