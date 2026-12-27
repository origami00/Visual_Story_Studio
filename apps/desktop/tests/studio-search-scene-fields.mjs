// Real native producers and retained search evidence; synthetic local projects only.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {runStudio} from './studio-native.mjs'

let lastSearch
await runStudio(async({page,open,request})=>{
 const projectId=(await request('list_projects',{})).value[0].id
 const call=async(command,args={})=>{const r=await request(command,{projectId,...args});assert.ok(!r.error,JSON.stringify(r));return r.value}
 const primary=(await call('refresh_project')).works[0],workId=primary.id,documentId=primary.documentId
 let view
 const edit=async action=>{view=await call('structure_read',{workId,documentId});return view=await call('structure_edit',{request:{workId,documentId,expectedRevision:view.revision,commandId:randomUUID(),action}})}
 await edit({kind:'createTemplate',name:'合成场景字段检索',description:'',levels:['幕','场']})
 const levels=view.templates.find(t=>t.id===view.templateId).levels
 const create=async(parentId,levelId,title)=>{await edit({kind:'create',parentId,levelId,data:{title,summary:'',notes:'',attributes:{}}});return view.selectedId}
 const parent=await create(null,levels[0].id,'检索幕'),nodeId=await create(parent,levels[1].id,'同名检索场'),otherId=await create(parent,levels[1].id,'同名检索场')
 const scene=async(id,change)=>{view=await call('structure_read',{workId,documentId});return edit({kind:'scene',sceneLevelId:levels[1].id,change:{...change,nodeId:id,revision:view.nodes.find(n=>n.id===id).revision}})}
 const words={goal:'灯塔目标求救',conflict:'灯塔冲突风暴',outcome:'灯塔结果会合',time:'灯塔时间黎明',place:'灯塔地点港湾'}
 const fields={title:'同名检索场',summary:'',status:'draft',progress:0,characterIds:[],eventIds:[],documentIds:[],...Object.fromEntries(Object.entries(words).map(([key,value])=>[key,'🌊前缀\r\n'+value+'。']))}
 await scene(nodeId,{kind:'edit',fields});await scene(otherId,{kind:'edit',fields})
 const clueText='🌊前缀\r\n同文线索港湾。'
 await scene(nodeId,{kind:'addClue',text:clueText});await scene(nodeId,{kind:'addClue',text:clueText});await scene(otherId,{kind:'addClue',text:clueText})
 const clueIds=view.nodes.find(n=>n.id===nodeId).scene.clues.map(c=>c.id)
 assert.equal(new Set(clueIds).size,2)
 const second=await call('test_search_second_document',{workId})
 await open()
 const button=name=>page.getByRole('button',{name,exact:true}),structure=()=>page.locator('dialog.structure-workspace')
 await button('文稿').click();await page.getByRole('menuitem',{name:'小说文稿 · 检索副稿',exact:true}).click()
 await page.waitForFunction(id=>document.querySelector('textarea.prose')?.dataset.document===id,second.chapterId)
 const prose=page.locator('textarea.prose'),body=await prose.inputValue()
 const showSearch=async()=>{await button('视图').click();await page.getByRole('menuitem',{name:'项目搜索与引用',exact:true}).click()}
 const search=async(query)=>{
  await showSearch();lastSearch=undefined
  await page.getByLabel('查找文字',{exact:true}).fill(query);await page.getByLabel('类型',{exact:true}).selectOption('storyNode');await button('搜索').click()
  await page.getByRole('list',{name:'搜索结果'}).getByRole('button').first().waitFor()
  assert.ok(lastSearch?.hits.length)
  return lastSearch
 }
 const pick=async(query,field,id=nodeId)=>{
  const found=await search(query)
  const index=found.hits.findIndex(h=>h.target.id===id&&h.target.selection?.field===field)
  assert.ok(index>=0,field+' actual native field hit')
  await page.getByRole('list',{name:'搜索结果'}).getByRole('button').nth(index).click()
  return {found,hit:found.hits[index]}
 }
 const checkLocation=async(field,query,id=nodeId)=>{
  await button('打开准确命中').click()
  const located=page.locator(`[data-entity-kind="storyNode"][data-entity-id="${id}"] [data-search-field="${field}"][data-search-located="true"]`)
  await located.waitFor();assert.equal(await page.evaluate(()=>window.getSelection()?.toString()),query)
  assert.equal(await prose.getAttribute('data-document'),second.chapterId)
  return located
 }
 const close=async()=>{await structure().getByRole('button',{name:'关闭',exact:true}).click();await structure().waitFor({state:'detached'})}
 for(const [key,word] of Object.entries(words)){
  const {hit}=await pick(word,'scene/'+key)
  assert.equal(hit.target.selection.start,'🌊前缀\n'.length,'UTF-16 offsets use LF projection')
  await checkLocation('scene/'+key,word);await close()
 }
 for(let i=0;i<2;i++){
  await pick('同文线索港湾',`scene/clues/${i}/text`)
  const located=await checkLocation(`scene/clues/${i}/text`,'同文线索港湾')
  assert.equal(await located.locator('..').getAttribute('data-clue-id'),clueIds[i]);await close()
 }
 await pick(words.goal,'scene/goal');await checkLocation('scene/goal',words.goal)
 await structure().getByRole('button',{name:'打开场景卡',exact:true}).click()
 const inspector=structure().getByRole('complementary',{name:'场景详情',exact:true})
 assert.equal(await inspector.getByLabel('目标',{exact:true}).inputValue(),fields.goal.replaceAll('\r\n','\n'))
 const changed='作者保存后的新目标𠮷'
 await inspector.getByLabel('目标',{exact:true}).fill(changed);await inspector.getByRole('button',{name:'保存场景',exact:true}).click()
 await inspector.getByRole('button',{name:'保存场景',exact:true}).waitFor({state:'visible'})
 await page.waitForFunction(()=>document.querySelector('.sci-heading small')===null)
 await close();await pick(changed,'scene/goal');await checkLocation('scene/goal',changed);await close()
 // Native revision recheck must reject a previously resolved duplicate clue after a source edit.
 const old=await pick('同文线索港湾','scene/clues/1/text')
 await scene(nodeId,{kind:'addClue',text:'后增的独立线索'})
 await button('打开准确命中').click()
 await page.getByRole('alert').filter({hasText:'内容已变化'}).waitFor()
 assert.equal(await structure().count(),0)
 assert.ok((await request('project_search_resolve',{request:{projectId,snapshotId:old.found.snapshotId,hitId:old.hit.id}})).error)
 await button('关闭搜索').click()
 await open();assert.equal(await prose.getAttribute('data-document'),second.chapterId);assert.equal(await prose.inputValue(),body)
 await pick('同文线索港湾','scene/clues/1/text')
 const reopened=await checkLocation('scene/clues/1/text','同文线索港湾')
 assert.equal(await reopened.locator('..').getAttribute('data-clue-id'),clueIds[1]);await close()
 const saved=await call('structure_read',{workId,documentId:second.documentId})
 assert.equal(saved.nodes.find(n=>n.id===nodeId).scene.goal,changed)
 assert.deepEqual(saved.nodes.find(n=>n.id===nodeId).scene.clues.slice(0,2).map(c=>c.id),clueIds)
 assert.equal(saved.nodes.find(n=>n.id===otherId).scene.goal,fields.goal)
 assert.deepEqual((await call('refresh_project')).works.find(w=>w.documentId===documentId).chapters,primary.chapters)
 console.log('PASS six native scene fields, same-name nodes, same-text clue identities, LF/UTF-16 spans, scene-card save and re-search, stale proof refusal and SQLite reopen with secondary prose preserved')
},{startupTimeoutMs:900000,timeoutMs:30000,expectedError:(command,error)=>command==='project_search_resolve'&&error==='SEARCH_STALE',afterReply(command,reply){if(command==='project_search')lastSearch=reply.value}})
