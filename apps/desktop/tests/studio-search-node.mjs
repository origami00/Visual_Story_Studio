import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {runStudio} from './studio-native.mjs'
import {desktopSchema} from './development-lineage.mjs'
await runStudio(async({page,open,request,schema})=>{
 assert.equal(schema,desktopSchema)
 const projectId=(await request('list_projects',{})).value[0].id
 const call=async(command,args={})=>{const reply=await request(command,{projectId,...args});assert.ok(!reply.error,JSON.stringify(reply));return reply.value}
 const project=await call('refresh_project'),work=project.works[0]
 let view=await call('structure_read',{workId:work.id,documentId:work.documentId})
 const edit=async action=>view=await call('structure_edit',{request:{workId:work.id,documentId:work.documentId,expectedRevision:view.revision,commandId:randomUUID(),action}})
 await edit({kind:'createTemplate',name:'合成定位结构',description:'',levels:['幕','场']})
 const level=view.templates.find(t=>t.id===view.templateId).levels[0].id
 await edit({kind:'create',parentId:null,levelId:level,data:{title:'合成定位节点',summary:'',notes:'🌊开始\r\n节点精确定位片段。',attributes:{}}})
 const id=view.selectedId
 await edit({kind:'create',parentId:id,levelId:view.templates.find(t=>t.id===view.templateId).levels[1].id,data:{title:'合成反向剧本节点',summary:'',notes:'',attributes:{}}})
 const scriptNode=view.selectedId
 const source=await call('create_variant',{request:{projectId,workId:work.id,nodeId:scriptNode,expectedNodeRevision:view.nodes.find(n=>n.id===scriptNode).revision,name:'反向引用原稿',mode:'blank',sourceVariantId:null,expectedSourceRevision:null,expectedSourceBlockRevision:null,relationType:null,commandId:randomUUID()}})
 const script=await call('create_node_screenplay',{request:{projectId,workId:work.id,nodeId:scriptNode,sourceVariantId:source.id,expectedNodeRevision:source.nodeRevision,expectedSourceRevision:source.revision,expectedBlockRevision:source.blockRevision,title:'合成反向引用剧本',seedFromText:false,commandId:randomUUID()}})
 const checkReverse=async(kind,query,targetId,destinationKind,destinationId)=>{
  const result=await call('project_search',{request:{projectId,workId:work.id,documentId:work.documentId,mode:'literal',requestId:randomUUID(),text:query,filterWorkId:null,worldId:null,kinds:[kind]}})
  const hit=result.hits.find(h=>h.target.id===targetId);assert.ok(hit,'native exact search target')
  const resolved=await call('project_search_resolve',{request:{projectId,snapshotId:result.snapshotId,hitId:hit.id}})
  const ref=resolved.references.find(r=>r.target.kind===destinationKind&&r.target.id===destinationId);assert.ok(ref,'native recorded reverse reference')
  const followed=await call('project_search_follow',{request:{projectId,snapshotId:result.snapshotId,hitId:hit.id,referenceId:ref.id}});assert.equal(followed.id,destinationId);assert.equal(followed.projectId,projectId)
  await call('project_search_release',{snapshotId:result.snapshotId})
 }
 await checkReverse('document','合成反向引用剧本',script.documentId,'storyNode',scriptNode)
 await checkReverse('storyNode','合成反向剧本节点',scriptNode,'document',script.documentId)
 const scriptVariant=(await call('list_variants',{workId:work.id})).nodes.find(n=>n.id===scriptNode).screenplays.find(s=>s.documentId===script.documentId).variantId
 await checkReverse('contentVariant','反向引用原稿',source.id,'contentVariant',scriptVariant)
 await checkReverse('contentVariant','合成反向引用剧本',scriptVariant,'contentVariant',source.id)
 const captureOne=async(kind,query,targetId)=>{
  const result=await call('project_search',{request:{projectId,workId:work.id,documentId:work.documentId,mode:'literal',requestId:randomUUID(),text:query,filterWorkId:null,worldId:null,kinds:[kind]}})
  const hit=result.hits.find(h=>h.target.id===targetId);assert.ok(hit,'active target before archive');return {result,hit}
 }
 const cachedDoc=await captureOne('document','合成反向引用剧本',script.documentId)
 const cachedNode=await captureOne('storyNode','合成反向剧本节点',scriptNode)
 const prior=await call('project_search_resolve',{request:{projectId,snapshotId:cachedNode.result.snapshotId,hitId:cachedNode.hit.id}})
 const priorReference=prior.references.find(r=>r.target.kind==='document'&&r.target.id===script.documentId);assert.ok(priorReference)
 await call('test_search_script_status',{documentId:script.documentId,archived:true})
 assert.ok((await request('project_search_resolve',{request:{projectId,snapshotId:cachedDoc.result.snapshotId,hitId:cachedDoc.hit.id}})).error,'cached archived document rejected')
 assert.ok((await request('project_search_follow',{request:{projectId,snapshotId:cachedNode.result.snapshotId,hitId:cachedNode.hit.id,referenceId:priorReference.id}})).error,'old reverse proof rejected')
 assert.ok((await request('project_search_catalog',{scope:{projectId,workId:work.id,documentId:script.documentId}})).error,'archived source scope rejected')
 for(const kind of ['document','contentVariant']){
  const result=await call('project_search',{request:{projectId,workId:work.id,documentId:work.documentId,mode:'literal',requestId:randomUUID(),text:'合成反向引用剧本',filterWorkId:null,worldId:null,kinds:[kind]}})
  assert.equal(result.hits.length,0,'retained archived target absent from active search');await call('project_search_release',{snapshotId:result.snapshotId})
 }
 const liveNode=await captureOne('storyNode','合成反向剧本节点',scriptNode)
 const live=await call('project_search_resolve',{request:{projectId,snapshotId:liveNode.result.snapshotId,hitId:liveNode.hit.id}})
 assert.ok(!live.references.some(r=>r.target.id===script.documentId||r.target.id===scriptVariant),'active reverse links omit archived targets')
 for(const snapshotId of [cachedDoc.result.snapshotId,cachedNode.result.snapshotId,liveNode.result.snapshotId])await call('project_search_release',{snapshotId})
 await call('test_search_script_status',{documentId:script.documentId,archived:false})
 await checkReverse('document','合成反向引用剧本',script.documentId,'storyNode',scriptNode)
 await checkReverse('contentVariant','合成反向引用剧本',scriptVariant,'contentVariant',source.id)
 console.log('PASS retained archived script titles/variants, stale reverse proofs and source scope refusal; restored targets resolve again')
 const second=await call('test_search_second_document',{workId:work.id})
 await page.getByRole('button',{name:'视图',exact:true}).click();await page.getByRole('menuitem',{name:'项目搜索与引用',exact:true}).click()
 await page.getByLabel('查找文字',{exact:true}).fill('副稿精确定位灯塔');await page.getByLabel('类型',{exact:true}).selectOption('text');await page.getByRole('button',{name:'搜索',exact:true}).click()
 await page.getByRole('list',{name:'搜索结果'}).getByRole('button').filter({hasText:'正文 · 检索副稿'}).click();await page.getByRole('button',{name:'打开准确命中',exact:true}).click()
 await page.waitForFunction(id=>document.querySelector('textarea.prose')?.dataset.document===id,second.chapterId)
 assert.equal(await page.locator('textarea.prose').inputValue(),'🌊副稿\n副稿精确定位灯塔。')
 await page.getByRole('button',{name:'视图',exact:true}).click();await page.getByRole('menuitem',{name:'项目搜索与引用',exact:true}).click()
 await page.getByLabel('查找文字',{exact:true}).fill('合成反向引用剧本');await page.getByLabel('类型',{exact:true}).selectOption('document');await page.getByRole('button',{name:'搜索',exact:true}).click()
 await page.getByRole('list',{name:'搜索结果'}).getByRole('button').filter({hasText:'文档 · 合成反向引用剧本'}).click()
 await page.getByRole('complementary',{name:'命中上下文与引用'}).getByRole('button').filter({hasText:'合成反向剧本节点'}).click()
 await page.waitForFunction(id=>document.querySelector('[data-search-located]')?.closest('[data-entity-id]')?.getAttribute('data-entity-id')===id,scriptNode)
 assert.equal(await page.locator('textarea.prose').getAttribute('data-document'),second.chapterId)
 await page.keyboard.press('Escape');await page.locator('dialog[open]').waitFor({state:'detached'})
 await page.getByRole('button',{name:'视图',exact:true}).click();await page.getByRole('menuitem',{name:'项目搜索与引用',exact:true}).click()
 await page.getByLabel('查找文字',{exact:true}).fill('节点精确定位片段');await page.getByLabel('类型',{exact:true}).selectOption('storyNode');await page.getByRole('button',{name:'搜索',exact:true}).click()
 await page.getByRole('list',{name:'搜索结果'}).getByRole('button').filter({hasText:'故事骨架 · 合成定位节点'}).click();await page.getByRole('button',{name:'打开准确命中',exact:true}).click()
 await page.waitForFunction(id=>document.querySelector('[data-search-located]')?.closest('[data-entity-id]')?.getAttribute('data-entity-id')===id,id)
 assert.equal(await page.evaluate(()=>window.getSelection()?.toString()),'节点精确定位片段')
 assert.equal(await page.locator('textarea.prose').getAttribute('data-document'),second.chapterId)
 await page.keyboard.press('Escape');await page.locator('dialog[open]').waitFor({state:'detached'});await open()
 assert.equal(await page.locator('textarea.prose').getAttribute('data-document'),second.chapterId);const actual=await call('structure_read',{workId:work.id,documentId:second.documentId});assert.equal(actual.documentId,second.documentId);assert.equal(actual.nodes.find(n=>n.id===id).notes,'🌊开始\r\n节点精确定位片段。')
 await page.getByRole('button',{name:'帮助',exact:true}).click();await page.getByRole('menuitem',{name:'搜索命令',exact:true}).click();await page.getByLabel('查找命令',{exact:true}).fill('跨作品与世界关系检索');await page.getByRole('option',{name:'跨作品与世界关系检索',exact:true}).click();await page.getByRole('dialog',{name:'跨作品与世界关系检索',exact:true}).waitFor();await page.getByRole('button',{name:'关闭搜索',exact:true}).click();await page.locator('dialog[open]').waitFor({state:'detached'})
 console.log('PASS recorded node-script reverse links, precise UI reference navigation, command palette and Studio story-node identity, exact secondary-document fence, mixed-newline UTF-16 field selection and database reopen')
},{startupTimeoutMs:900000,timeoutMs:30000})
