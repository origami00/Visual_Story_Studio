import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {runStudio} from './studio-native.mjs'
// All scores, historical snapshots, evidence and conflicts come from Rust.
await runStudio(async({page,open,request,commands})=>{
 const button=name=>page.getByRole('button',{name,exact:true}),field=name=>page.getByLabel(name,{exact:true}),prose=page.locator('textarea.prose')
 const projectId=(await request('list_projects',{})).value[0].id
 const call=async(command,args={})=>{const r=await request(command,{projectId,...args});assert.ok(!r.error,JSON.stringify(r));return r.value}
 const primary=(await call('refresh_project')).works[0],workId=primary.id,documentId=primary.documentId
 let native=await call('read_curves',{workId,documentId})
 const tension=native.series.find(s=>s.name==='夜航记录'),time=native.series.find(s=>s.name==='现场时长'),root=tension.parentNodeId
 const samples=native.analysis.find(a=>a.seriesId===tension.id).samples,first=samples[0].nodeId,gap=samples[1].nodeId
 const duration=native.definitions.find(d=>d.id===time.definitionId),history=native.history.find(h=>h.name==='更新自动曲线候选')
 const second=await call('test_search_second_document',{workId})
 await open();await button('文稿').click();await page.getByRole('menuitem',{name:'小说文稿 · 检索副稿',exact:true}).click();await page.waitForFunction(id=>document.querySelector('textarea.prose')?.dataset.document===id,second.chapterId)
 const manuscript=await prose.inputValue()
 const show=async()=>{await button('故事').click();await page.getByRole('menuitem',{name:'故事曲线与分析',exact:true}).click();await field('父级故事节点').selectOption(root);await field('曲线指标').selectOption(tension.definitionId);await field('曲线系列').selectOption(tension.id)}
 const comparison=()=>page.getByRole('dialog',{name:'跨指标对读与历史复核',exact:true}),card=id=>comparison().locator(`[data-comparison-series="${id}"]`)
 const chooseTime=()=>comparison().getByRole('checkbox',{name:new RegExp('现场时长.*'+time.id)}).check()
 const ready=()=>comparison().getByText('正在读取并核验曲线…',{exact:true}).waitFor({state:'hidden'})
 await show();await button('跨指标对读').click();await ready();await chooseTime();await field('共同采样节点').selectOption(first)
 assert.equal(await card(tension.id).locator(`[data-curve-cursor="${first}"]`).count(),1);assert.equal(await card(time.id).locator(`[data-curve-cursor="${first}"]`).count(),1)
 assert.match(await card(tension.id).innerText(),/人工评分.*人工锁定/);assert.match(await card(tension.id).innerText(),/来源系列修订/);assert.match(await card(tension.id).innerText(),/自动候选失效不撤销作者保存/)
 assert.match(await card(time.id).innerText(),/时长（分钟）/);assert.match(await card(time.id).innerText(),/0—180/)
 await field('共同采样节点').selectOption(gap);assert.match(await card(tension.id).innerText(),/过期派生/);assert.match(await card(time.id).getByRole('region',{name:'当前评分',exact:true}).innerText(),/未评分.*有效值 —/)
 assert.equal(await card(tension.id).locator('svg .primary circle').count(),1,'stale derived gap is not plotted');assert.equal(await card(time.id).locator('svg .primary circle').count(),1,'absent minute value is not zero')
 await field('对读历史参照').selectOption(history.id);await ready();await field('共同采样节点').selectOption(first)
 assert.match(await card(time.id).getByRole('region',{name:'历史当前差异',exact:true}).innerText(),/：10/);assert.match(await card(tension.id).getByRole('region',{name:'历史当前差异',exact:true}).innerText(),/自动候选或来源核验已变更/)
 await field('共同采样节点').selectOption(gap);assert.match(await card(time.id).innerText(),/当前评分已移除/);assert.match(await card(tension.id).getByRole('region',{name:'当时评分（非当前证据）',exact:true}).innerText(),/可信派生/)
 assert.equal(await card(tension.id).locator(`[data-curve-cursor="${gap}"]`).count(),2,'current and historical axes select the same actual node')
 console.log('Passed independent metric axes, synchronized exact node cursor, missing/stale gaps and immutable as-of historical trust')

 await field('共同采样节点').selectOption(first)
 const edit=async action=>{native=await call('read_curves',{workId,documentId:second.documentId});return call('mutate_curves',{request:{projectId,documentId:second.documentId,workId,expectedRevision:native.revision,expectedStructureRevision:native.structureRevision,commandId:randomUUID(),action}})}
 await edit({kind:'setPoints',seriesId:time.id,points:[{nodeId:first,value:45,weight:1,locked:false,annotation:'合成量表事实',isTurningPoint:false}]})
 await card(time.id).getByRole('button',{name:'在评分与证据中定位此节点',exact:true}).click();await comparison().getByRole('alert').filter({hasText:'曲线或骨架已变化'}).waitFor();assert.equal(await comparison().count(),1)
 await button('复核当前记录').click();await ready();assert.match(await card(time.id).getByRole('region',{name:'历史当前差异',exact:true}).innerText(),/：15/)
 const {id,revision,isSystem,...data}=duration
 await edit({kind:'editDefinition',id,expectedRevision:revision,data:{...data,description:'作者确认新版量表说明'}})
 await button('复核当前记录').click();await ready();const difference=await card(time.id).getByRole('region',{name:'历史当前差异',exact:true}).innerText();assert.match(difference,/指标定义或版本不同/);assert.match(difference,/：—/)
 await card(time.id).getByRole('button',{name:'在评分与证据中定位此节点',exact:true}).click();await comparison().waitFor({state:'detached'});assert.equal(await field('曲线指标').inputValue(),time.definitionId);assert.equal(await field('曲线系列').inputValue(),time.id)
 await page.locator(`.curve-samples tr[data-node-id="${first}"][data-located=true]`).waitFor();await page.waitForFunction(id=>document.activeElement?.getAttribute('data-node-id')===id,first);await field('证据采样节点').waitFor();assert.equal(await field('证据采样节点').inputValue(),first);await page.getByRole('region',{name:'作品弧光参照',exact:true}).getByText('守灯',{exact:true}).waitFor()
 console.log('Passed external-save refusal, explicit reread, definition-version delta fence and exact metric/node/evidence/arc return')

 await field('评分：验灯').dispatchEvent('compositionstart');assert.equal(await button('跨指标对读').isDisabled(),true);await field('评分：验灯').dispatchEvent('compositionend');await field('评分：验灯').fill('46');assert.equal(await button('跨指标对读').isDisabled(),true);await button('放弃本次评分').click();assert.equal(await field('评分：验灯').inputValue(),'45')
 await button('跨指标对读').click();await ready();await field('共同采样节点').selectOption(gap);await card(time.id).getByRole('button',{name:'在评分与证据中定位此节点',exact:true}).click();await comparison().waitFor({state:'detached'});await field('证据采样节点').waitFor();assert.equal(await field('证据采样节点').inputValue(),gap);assert.equal(await field('评分：空泊').inputValue(),'')
 await button('关闭').click();await open();assert.equal(await prose.getAttribute('data-document'),second.chapterId);assert.equal(await prose.inputValue(),manuscript);await show();await field('曲线指标').selectOption(time.definitionId);assert.equal(await field('评分：验灯').inputValue(),'45');assert.equal(await field('评分：空泊').inputValue(),'')
 const final=await call('refresh_project');assert.deepEqual(final.works.find(w=>w.documentId===primary.documentId).chapters,primary.chapters);assert.equal(commands.filter(c=>c==='mutate_curves').length,0,'read comparison and navigation never write scores')
 console.log('Passed dirty/IME barrier, repeated-node evidence navigation, real SQLite reopen and unchanged independent prose')
 // A real D02 archive must not silently move the cursor to a same-name sibling.
 native=await call('read_curves',{workId,documentId:second.documentId})
 const lower=native.series.find(s=>s.name==='空泊下级'),leaf=native.analysis.find(a=>a.seriesId===lower.id).samples[0].nodeId,sourceHistory=native.history[0].id
 const structure=async action=>{const base=await call('structure_read',{workId,documentId:second.documentId});return call('structure_edit',{request:{workId,documentId:second.documentId,expectedRevision:base.revision,commandId:randomUUID(),action}})}
 const created=await structure({kind:'create',parentId:gap,levelId:native.nodes.find(n=>n.id===leaf).levelId,data:{title:'后桅交接',summary:'',notes:'',attributes:{}}}),sibling=created.selectedId
 await field('父级故事节点').selectOption(gap);await field('曲线指标').selectOption(tension.definitionId);await field('曲线系列').selectOption(lower.id);await button('跨指标对读').click();await ready();await field('共同采样节点').selectOption(leaf)
 await edit({kind:'removePoint',seriesId:lower.id,nodeId:leaf});await structure({kind:'archive',nodeId:leaf})
 await card(lower.id).getByRole('button',{name:'在评分与证据中定位此节点',exact:true}).click();await comparison().getByRole('alert').filter({hasText:'曲线或骨架已变化'}).waitFor();await button('复核当前记录').click();await ready()
 await card(lower.id).getByRole('region',{name:'当前评分',exact:true}).getByText(/此版本未包含该节点|此版本节点已归档/).waitFor();assert.equal(await field('共同采样节点').inputValue(),leaf);assert.equal(await card(lower.id).getByRole('button',{name:'在评分与证据中定位此节点',exact:true}).isDisabled(),true);assert.equal(await card(lower.id).locator('[data-curve-cursor]').count(),0)
 await field('对读历史参照').selectOption(sourceHistory);await ready();assert.equal(await field('共同采样节点').inputValue(),leaf);assert.match(await card(lower.id).getByRole('region',{name:'当时评分（非当前证据）',exact:true}).innerText(),/3.5/);assert.equal(await card(lower.id).locator(`[data-curve-cursor="${leaf}"]`).count(),1)
 await field('共同采样节点').selectOption(sibling);await card(lower.id).getByRole('button',{name:'在评分与证据中定位此节点',exact:true}).click();await comparison().waitFor({state:'detached'});await field('证据采样节点').waitFor();assert.equal(await field('证据采样节点').inputValue(),sibling);await page.waitForFunction(id=>document.activeElement?.getAttribute('data-node-id')===id,sibling)
 await button('关闭').click();await open();assert.equal(await prose.getAttribute('data-document'),second.chapterId);assert.equal(await prose.inputValue(),manuscript);assert.equal(commands.filter(c=>c==='mutate_curves').length,0)
 console.log('Passed real D02 source archive, retained unavailable ID, historical source review and explicit same-name sibling navigation')
},{testName:'curves::comparison_tests::chromium_transport',startupTimeoutMs:900000,timeoutMs:30000})
