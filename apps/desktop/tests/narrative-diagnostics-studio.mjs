// Full Studio, actual writer save barrier and actual Rust/SQLite diagnostic routes.
import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'
import {desktopSchema} from './development-lineage.mjs'
await runStudio(async({page,commands,open,schema})=>{
 assert.equal(schema,desktopSchema)
 const button=name=>page.getByRole('button',{name,exact:true})
 const fixture=(await page.evaluate(()=>window.testCommand('diagnostic_fixture',{}))).value
 const prose=page.locator('textarea.prose');const body='诊断入口前的真实正文\n𠮷字与空行\n\n保持原稿。';await prose.fill(body)
 const diagnostics=()=>page.locator('dialog.nd-workspace')
 const detail=()=>diagnostics().getByRole('region',{name:'叙事观察证据',exact:true})
 async function show(domain='',query='') {await button('故事').click();await page.getByRole('menuitem',{name:'结构与叙事诊断',exact:true}).click();await diagnostics().getByText('已检查',{exact:true}).first().waitFor();await diagnostics().getByLabel('检查范围',{exact:true}).selectOption(domain);await diagnostics().getByLabel('搜索诊断证据',{exact:true}).fill(query)}
 async function locate(label){await detail().locator('article').filter({hasText:label}).getByRole('button',{name:'定位原始记录',exact:true}).click()}
 async function closeStructure(){await page.locator('dialog.structure-workspace').getByRole('button',{name:'关闭',exact:true}).click();await page.locator('dialog.structure-workspace').waitFor({state:'hidden'})}
 async function closeCurves(){await page.locator('dialog.curve-workspace').getByRole('button',{name:'关闭',exact:true}).click();await page.locator('dialog.story-panel').waitFor({state:'hidden'})}
 async function closeEvents(){await button('关闭故事事件').click();await page.locator('dialog.story-panel').waitFor({state:'hidden'})}
 async function closeArcs(){await button('关闭人物状态与弧光').click();await page.locator('dialog.story-panel').waitFor({state:'hidden'})}
 await show('structure','钥匙带海盐');assert.ok(commands.indexOf('save_document')>=0&&commands.indexOf('save_document')<commands.indexOf('read_narrative_diagnostics'));await locate('已保存伏笔：钥匙带海盐𠮷');await page.locator(`[data-clue-id="${fixture.clueId}"][data-located=true]`).waitFor();assert.equal(await page.locator('dialog.structure-workspace').getByRole('button',{name:'场序',exact:true}).getAttribute('aria-pressed'),'true');await closeStructure();assert.equal(await prose.inputValue(),body)
 console.log('Passed full Studio save-before-diagnostics and exact clue route')
 await show('curves','尚未评分');await locate('幕中各场 · 来信');await page.locator(`.curve-samples tr[data-node-id="${fixture.missingId}"][data-located=true]`).waitFor();assert.equal(await page.getByLabel('曲线系列',{exact:true}).inputValue(),fixture.seriesId);await closeCurves()
 await show('alignment');await locate('幕中各场 · 失物');await page.locator(`.curve-samples tr[data-node-id="${fixture.sourceId}"][data-located=true]`).waitFor();await closeCurves()
 await show('arcs');await locate('阿宁 · 人物弧光');await button('作品弧光').waitFor();assert.equal(await button('作品弧光').getAttribute('aria-pressed'),'true');await closeArcs()
 await show('arcs');await locate('选择信任 · 信任');await page.locator(`[data-state-change-id="${fixture.changeId}"][data-located=true]`).waitFor();await closeArcs()
 console.log('Passed full Studio series/sample, authored point, arc and state-change ID routes')
 await show('alignment');await locate('独立呈现二');await page.locator(`[data-story-usage-id="${fixture.presentationIds[1]}"][data-story-usage-kind=eventPresentation][data-located=true]`).waitFor();await closeEvents()
 await show('alignment');await locate('选择信任 · 激励事件档案');await page.locator(`[data-story-usage-id="${fixture.eventId}"][data-story-usage-kind=incitingIncident][data-located=true]`).waitFor();await closeEvents()
 await show('alignment');await locate('阿宁 · 正式场景关联');await page.locator(`[data-story-usage-id="${fixture.castId}"][data-story-usage-kind=sceneCharacter][data-located=true]`).waitFor();await closeStructure()
 await show('structure','回收节点已归档');await locate('归档回收节点');await page.locator('dialog.structure-workspace').getByRole('heading',{name:'归档回收节点',exact:true}).waitFor();assert.equal(await page.locator('dialog.structure-workspace').getByRole('button',{name:'已归档',exact:true}).getAttribute('aria-pressed'),'true');await closeStructure()
 console.log('Passed full Studio independent presentation, incident, cast and archived-node routes')
 await show('structure','钥匙带海盐');const changed=await page.evaluate(()=>window.testCommand('fixture_resolve_first',{}));assert.ok(!changed.error);await locate('已保存伏笔：钥匙带海盐𠮷');await diagnostics().getByText('这项观察已变化或不再适用，已重新检查。',{exact:true}).waitFor();assert.equal(await page.locator('dialog.structure-workspace').count(),0);await diagnostics().getByRole('button',{name:'关闭',exact:true}).click();assert.equal(await prose.inputValue(),body)
 await open();assert.equal(await prose.inputValue(),body);await show();await page.evaluate(()=>window.synthetic.close());assert.equal(await page.evaluate(()=>window.synthetic.closed),false);await diagnostics().getByRole('button',{name:'关闭',exact:true}).click();await page.evaluate(()=>window.synthetic.close());await page.waitForFunction(()=>window.synthetic.closed)
 console.log('Passed full Studio stale proof refusal, SQLite reopen, unchanged prose and released close guard')
},{testName:'narrative_diagnostics::tests::studio_transport',startupTimeoutMs:900000})
