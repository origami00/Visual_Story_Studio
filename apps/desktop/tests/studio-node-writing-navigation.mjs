import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {runStudio} from './studio-native.mjs'
await runStudio(async({page,open,request,commands})=>{
 const button=name=>page.getByRole('button',{name,exact:true});const prose=page.locator('textarea.prose')
 const projectId=(await request('list_projects',{})).value[0].id
 const call=async(command,args={})=>{const r=await request(command,{projectId,...args});assert.ok(!r.error,JSON.stringify(r));return r.value}
 const primary=(await call('refresh_project')).works[0],workId=primary.id
 let view=await call('structure_read',{workId,documentId:primary.documentId})
 const edit=async action=>view=await call('structure_edit',{request:{workId,documentId:primary.documentId,expectedRevision:view.revision,commandId:randomUUID(),action}})
 await edit({kind:'createTemplate',name:'导航自定义三级',description:'合成数据',levels:['篇','幕','节']})
 const levels=view.templates.find(t=>t.id===view.templateId).levels
 const create=async(parentId,levelId,title)=>{await edit({kind:'create',parentId,levelId,data:{title,summary:'',notes:'',attributes:{}}});return view.selectedId}
 const root=await create(null,levels[0].id,'导航根'),middle=await create(root,levels[1].id,'导航幕')
 const target=await create(middle,levels[2].id,'相同场景'),other=await create(middle,levels[2].id,'相同场景')
 const catalog=()=>call('list_variants',{workId})
 const createVariant=async(nodeId,name,text)=>{
  const node=(await catalog()).nodes.find(n=>n.id===nodeId)
  const v=await call('create_variant',{request:{projectId,workId,nodeId,expectedNodeRevision:node.revision,name,mode:'blank',sourceVariantId:null,expectedSourceRevision:null,expectedSourceBlockRevision:null,relationType:null,commandId:randomUUID()}})
  return call('save_variant',{request:{projectId,workId,nodeId,variantId:v.id,expectedRevision:v.revision,expectedBlockRevision:v.blockRevision,text,copyOnWrite:false,restoreRevisionId:null,commandId:randomUUID()}})
 }
 const first=await createVariant(target,'首份稿','主正文须保留。'),second=await createVariant(target,'同名改编稿','目标非主正文𠮷。'),foreign=await createVariant(other,'同名改编稿','另一个同名节点的正文。')
 const createScript=async(v)=>{const node=(await catalog()).nodes.find(n=>n.id===v.nodeId);return call('create_node_screenplay',{request:{projectId,workId,nodeId:v.nodeId,sourceVariantId:v.id,expectedNodeRevision:node.revision,expectedSourceRevision:v.revision,expectedBlockRevision:v.blockRevision,title:'同名节点剧本',seedFromText:true,commandId:randomUUID()}})}
 const script=await createScript(second),otherScript=await createScript(foreign)
 const manuscript=await call('test_search_second_document',{workId})
 await open();await button('文稿').click();await page.getByRole('menuitem',{name:'小说文稿 · 检索副稿',exact:true}).click();await page.waitForFunction(id=>document.querySelector('textarea.prose')?.dataset.document===id,manuscript.chapterId)
 const original='副稿输入经过导航保存屏障𠮷。';await prose.fill(original);await page.getByTestId('open-story').click()
 const structure=()=>page.locator('dialog.structure-workspace')
 await structure().locator(`[data-structure-id="${target}"] .node-choice`).click()
 const links=()=>structure().getByRole('region',{name:'节点正文与剧本',exact:true})
 async function showLinks(){const start=links().getByRole('button',{name:'读取节点文稿',exact:true});if(await start.count())await start.click();await links().getByText('正在读取节点文稿…',{exact:true}).waitFor({state:'hidden'})}
 await showLinks();await links().getByRole('button',{name:'同名改编稿',exact:true}).click();await page.getByRole('textbox',{name:'变体正文',exact:true}).waitFor();assert.equal(await page.getByLabel('故事节点').inputValue(),target);assert.equal(await page.getByRole('textbox',{name:'变体正文',exact:true}).inputValue(),second.text)
 await page.getByRole('textbox',{name:'变体正文',exact:true}).fill('目标非主正文的已保存更新𠮷。');await button('返回作品').click();await page.getByRole('dialog',{name:'保留未保存变体',exact:true}).waitFor();assert.equal(await structure().count(),0);await button('继续编辑').click();await button('返回作品').click();await button('保存并继续').click();await structure().locator(`[data-entity-id="${target}"]`).waitFor()
 assert.equal(await prose.getAttribute('data-document'),manuscript.chapterId);assert.equal(await prose.inputValue(),original)
 const afterVariant=await catalog();assert.equal(afterVariant.nodes.find(n=>n.id===target).variants.find(v=>v.id===first.id).text,first.text);assert.equal(afterVariant.nodes.find(n=>n.id===other).variants.find(v=>v.id===foreign.id).text,foreign.text)
 console.log('Passed custom-level exact non-primary variant navigation, unsaved guard and second-manuscript return')
 await structure().getByRole('button',{name:'打开场景卡',exact:true}).click();await page.getByLabel('场景标题',{exact:true}).waitFor();assert.equal(await structure().getByLabel('场景层级',{exact:true}).inputValue(),levels[2].id);await structure().locator(`[data-scene-id="${target}"][aria-pressed=true]`).waitFor()
 await showLinks();await page.getByLabel('场景标题',{exact:true}).dispatchEvent('compositionstart');await links().getByRole('button',{name:'同名节点剧本',exact:true}).click();await links().getByText('请先完成当前输入。',{exact:true}).waitFor();assert.equal(await page.locator('textarea[data-sp-key]').count(),0);await page.getByLabel('场景标题',{exact:true}).dispatchEvent('compositionend');await links().getByRole('button',{name:'同名节点剧本',exact:true}).click();const action=page.locator('textarea[data-sp-key]').first();await action.waitFor();assert.equal(await action.inputValue(),second.text);await action.fill('仅目标剧本保存此动作𠮷。');await button('关闭剧本').click();await button('保存并关闭').waitFor();assert.equal(await structure().count(),0);await button('保存并关闭').click();await structure().locator(`[data-scene-id="${target}"][aria-pressed=true]`).waitFor();assert.equal(await prose.getAttribute('data-document'),manuscript.chapterId)
 await structure().getByRole('button',{name:'在骨架查看此节点',exact:true}).click();await structure().locator(`[data-entity-id="${target}"]`).waitFor()
 const unchanged=await call('open_screenplay',{documentId:otherScript.documentId});assert.equal(unchanged.lines[0].text,foreign.text)
 const savedScript=await call('open_screenplay',{documentId:script.documentId});assert.equal(savedScript.lines[0].text,'仅目标剧本保存此动作𠮷。')
 console.log('Passed exact scene card and same-title script navigation, script save guard and source-card return')
 await showLinks();const fresh=(await catalog()).nodes.find(n=>n.id===target).variants.find(v=>v.id===second.id)
 await call('save_variant',{request:{projectId,workId,nodeId:target,variantId:fresh.id,expectedRevision:fresh.revision,expectedBlockRevision:fresh.blockRevision,text:'另一写入后的真实最新稿。',copyOnWrite:false,restoreRevisionId:null,commandId:randomUUID()}})
 await links().getByRole('button',{name:'同名改编稿',exact:true}).click();await structure().getByText('节点或文稿已经变化，请重新读取后选择。',{exact:true}).first().waitFor();assert.equal(await page.getByRole('textbox',{name:'变体正文',exact:true}).count(),0)
 await links().getByRole('button',{name:'重新读取节点文稿',exact:true}).click();await links().getByRole('button',{name:'同名改编稿',exact:true}).click();await page.getByRole('textbox',{name:'变体正文',exact:true}).waitFor();assert.equal(await page.getByRole('textbox',{name:'变体正文',exact:true}).inputValue(),'另一写入后的真实最新稿。');await button('返回作品').click();await structure().locator(`[data-entity-id="${target}"]`).waitFor();await structure().getByRole('button',{name:'关闭',exact:true}).click();await open();assert.equal(await prose.getAttribute('data-document'),manuscript.chapterId);assert.equal(await prose.inputValue(),original)
 const final=await call('refresh_project');assert.deepEqual(final.works.find(w=>w.documentId===primary.documentId).chapters,primary.chapters)
 assert.ok(commands.includes('save_document'));console.log('Passed native stale-target refusal, explicit refresh, exact reopened manuscript and unchanged independent prose')
 await page.getByTestId('open-story').click();await structure().locator(`[data-structure-id="${target}"] .node-choice`).click();await showLinks();await links().getByRole('button',{name:'同名改编稿',exact:true}).click();await page.getByRole('textbox',{name:'变体正文',exact:true}).fill('窗口关闭前明确保存的节点正文。');await page.evaluate(()=>window.synthetic.close());await page.getByRole('dialog',{name:'保留未保存变体',exact:true}).waitFor();assert.equal(await page.evaluate(()=>window.synthetic.closed),false);await button('保存并继续').click();await page.waitForFunction(()=>window.synthetic.closed);assert.equal(await structure().count(),0);assert.equal((await catalog()).nodes.find(n=>n.id===target).variants.find(v=>v.id===second.id).text,'窗口关闭前明确保存的节点正文。')
 console.log('Passed source-aware window close through the real variant unsaved-save barrier without reopening planning')
},{timeoutMs:30000,startupTimeoutMs:900000})
