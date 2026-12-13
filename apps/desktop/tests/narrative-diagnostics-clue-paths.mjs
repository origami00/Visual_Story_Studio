// Real saved clue producers; diagnostic evidence remains read-only and optional.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {runStudio} from './studio-native.mjs'
await runStudio(async({page,open,request,commands})=>{
 const projectId=(await request('list_projects',{})).value[0].id
 const call=async(command,args={})=>{const r=await request(command,{projectId,...args});assert.ok(!r.error,JSON.stringify(r));return r.value}
 const primary=(await call('refresh_project')).works[0],workId=primary.id,documentId=primary.documentId
 let view=await call('structure_read',{workId,documentId})
 const edit=async action=>{view=await call('structure_read',{workId,documentId});return view=await call('structure_edit',{request:{workId,documentId,expectedRevision:view.revision,commandId:randomUUID(),action}})}
 await edit({kind:'createTemplate',name:'有意倒叙的幕场',description:'合成作者保留回环安排',levels:['幕','场']})
 const levels=view.templates.find(t=>t.id===view.templateId).levels
 const node=async(parentId,levelId,title)=>{await edit({kind:'create',parentId,levelId,data:{title,summary:'',notes:'作者有意安排呼应与倒叙，不是时间错误。',attributes:{}}});return view.selectedId}
 const now=await node(null,levels[0].id,'现在幕'),past=await node(null,levels[0].id,'回忆幕')
 const source=await node(now,levels[1].id,'同名场景'),target=await node(past,levels[1].id,'同名场景')
 const scene=async(nodeId,change)=>{view=await call('structure_read',{workId,documentId});return edit({kind:'scene',sceneLevelId:levels[1].id,change:{...change,nodeId,revision:view.nodes.find(n=>n.id===nodeId).revision}})}
 const note1='钟面停在黎明𠮷',note2='回声回到钟面𠮷'
 await scene(source,{kind:'addClue',text:note1});const first=view.nodes.find(n=>n.id===source).scene.clues[0].id
 await scene(target,{kind:'addClue',text:note2});const second=view.nodes.find(n=>n.id===target).scene.clues[0].id
 await scene(source,{kind:'resolveClue',clueId:first,targetId:target,targetRevision:view.nodes.find(n=>n.id===target).revision})
 await scene(target,{kind:'resolveClue',clueId:second,targetId:source,targetRevision:view.nodes.find(n=>n.id===source).revision})
 const manuscript=await call('test_search_second_document',{workId})
 await open();const button=name=>page.getByRole('button',{name,exact:true});await button('文稿').click();await page.getByRole('menuitem',{name:'小说文稿 · 检索副稿',exact:true}).click();await page.waitForFunction(id=>document.querySelector('textarea.prose')?.dataset.document===id,manuscript.chapterId)
 const prose=page.locator('textarea.prose'),body='作者正文保持独立，循环关联可有意保留𠮷。';await prose.fill(body)
 const diagnostics=()=>page.locator('dialog.nd-workspace'),structure=()=>page.locator('dialog.structure-workspace')
 const detail=()=>diagnostics().getByRole('region',{name:'叙事观察证据',exact:true})
 const report=()=>call('read_narrative_diagnostics',{documentId:manuscript.documentId,workId})
 const circles=r=>r.findings.filter(f=>f.rule==='clue_closed_payoff_path')
 async function show(query='伏笔回收关联形成闭合路径'){await button('故事').click();await page.getByRole('menuitem',{name:'结构与叙事诊断',exact:true}).click();await diagnostics().getByText('已检查',{exact:true}).first().waitFor();await diagnostics().getByLabel('检查范围',{exact:true}).selectOption('structure');await diagnostics().getByLabel('搜索诊断证据',{exact:true}).fill(query)}
 async function locate(){await detail().locator('article').filter({hasText:'已保存伏笔：'+note1}).getByRole('button',{name:'定位原始记录',exact:true}).click()}
 async function closeStructure(){await structure().getByRole('button',{name:'关闭',exact:true}).click();await structure().waitFor({state:'hidden'})}
 await show();await detail().getByRole('heading',{name:'伏笔回收关联形成闭合路径',exact:true}).waitFor();await detail().getByText(/不代表事件发生时间或阅读先后/).waitFor();await detail().getByText(/可保持原样/).waitFor()
 const before=await report();assert.equal(before.ruleset,'vss.narrative_observations.v2');assert.equal(circles(before).length,1);assert.equal(circles(before)[0].evidence.filter(e=>e.location.kind==='clue').length,2);assert.ok(commands.indexOf('save_document')>=0&&commands.indexOf('save_document')<commands.indexOf('read_narrative_diagnostics'))
 await locate();const row=()=>structure().locator(`[data-clue-id="${first}"][data-located=true]`);await row().waitFor();await structure().locator(`[data-scene-id="${source}"][aria-pressed=true]`).waitFor();assert.equal(await prose.getAttribute('data-document'),manuscript.chapterId);await row().getByRole('button',{name:'重新打开',exact:true}).click();await row().getByText('未回收',{exact:true}).waitFor();await closeStructure();assert.equal(await prose.inputValue(),body)
 await show();const opened=await report();assert.equal(circles(opened).length,0);await diagnostics().getByRole('button',{name:'关闭',exact:true}).click()
 console.log('Passed author-neutral closed-path evidence, exact same-title source clue and explicit author change removing the observation')
 await show(note1);await locate();await row().getByRole('button',{name:'指定回收场',exact:true}).click();await row().getByLabel('回收场景',{exact:true}).selectOption(target);await row().getByRole('button',{name:'确认回收',exact:true}).click();await row().getByText('已回收',{exact:true}).waitFor();await closeStructure();await show();assert.equal(circles(await report()).length,1)
 await edit({kind:'move',nodeId:past,parentId:null,index:0});await locate();await diagnostics().getByText('已保存事实发生变化，已重新检查。请核对最新证据后再定位。',{exact:true}).waitFor();assert.equal(await structure().count(),0);await locate();await row().waitFor();await closeStructure();assert.equal(await prose.inputValue(),body)
 console.log('Passed explicit rebind, stale-proof refusal and refreshed exact clue navigation without treating branch order as an error')
 const saved=await report();await open();assert.equal(await prose.getAttribute('data-document'),manuscript.chapterId);assert.equal(await prose.inputValue(),body);await show();const reopened=await report();assert.equal(reopened.snapshot,saved.snapshot);assert.equal(circles(reopened).length,1);await locate();await row().waitFor();await closeStructure();assert.equal(await prose.inputValue(),body)
 const after=(await call('refresh_project')).works.find(w=>w.documentId===primary.documentId);assert.deepEqual(after.chapters,primary.chapters);const current=await call('structure_read',{workId,documentId});assert.equal(current.nodes.find(n=>n.id===source).scene.clues[0].text,note1);assert.equal(current.nodes.find(n=>n.id===target).scene.clues[0].id,second)
 console.log('Passed SQLite reopen, independent manuscript preservation and stable original clue identities')
},{timeoutMs:30000,startupTimeoutMs:900000})
