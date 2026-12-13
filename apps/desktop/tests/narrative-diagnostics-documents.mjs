// Same Work, two real prose documents; use the existing D02 manuscript route.
import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'
await runStudio(async({page,commands,open})=>{
 const button=name=>page.getByRole('button',{name,exact:true})
 const fixture=(await page.evaluate(()=>window.testCommand('diagnostic_fixture',{}))).value
 const snapshots=async()=>(await page.evaluate(()=>window.testCommand('fixture_document_snapshots',{}))).value
 const before=await snapshots();assert.notEqual(before.primary.documentId,before.other.documentId);assert.equal(before.primary.id,before.other.id)
 const prose=page.locator('textarea.prose');assert.equal(await prose.inputValue(),before.primary.chapters[0].text)
 async function chooseOther(){await button('文稿').click();await page.getByRole('menuitem',{name:'小说文稿 · 乙稿',exact:true}).click();await page.waitForFunction(text=>document.querySelector('textarea.prose')?.value===text,before.other.chapters[0].text)}
 await chooseOther();const body='乙稿另存的正文𠮷。\n\n同作品，独立文稿。';await prose.fill(body)
 const diagnostic=()=>page.locator('dialog.nd-workspace')
 async function show(domain,query=''){await button('故事').click();await page.getByRole('menuitem',{name:'结构与叙事诊断',exact:true}).click();await diagnostic().getByText('已检查',{exact:true}).first().waitFor();assert.equal(await diagnostic().getByText('已检查',{exact:true}).count(),5);await diagnostic().getByLabel('检查范围',{exact:true}).selectOption(domain);await diagnostic().getByLabel('搜索诊断证据',{exact:true}).fill(query)}
 async function locate(label){await diagnostic().getByRole('region',{name:'叙事观察证据',exact:true}).locator('article').filter({hasText:label}).getByRole('button',{name:'定位原始记录',exact:true}).click()}
 const structure=()=>page.locator('dialog.structure-workspace')
 async function closeStructure(){await structure().getByRole('button',{name:'关闭',exact:true}).click();await structure().waitFor({state:'hidden'})}
 await show('structure','钥匙带海盐');const saved=await snapshots();assert.deepEqual(saved.primary,before.primary);assert.equal(saved.other.chapters[0].text,body);assert.equal(saved.other.documentId,fixture.otherDocumentId);assert.ok(commands.indexOf('save_document')>=0&&commands.indexOf('save_document')<commands.indexOf('read_narrative_diagnostics'))
 await locate('已保存伏笔：钥匙带海盐𠮷');await page.locator(`[data-clue-id="${fixture.clueId}"][data-located=true]`).waitFor();await closeStructure();assert.equal(await prose.inputValue(),body)
 console.log('Passed exact second-manuscript save barrier and clue route with the primary manuscript unchanged')
 await show('curves','尚未评分');await locate('幕中各场 · 来信');await page.locator(`.curve-samples tr[data-node-id="${fixture.missingId}"][data-located=true]`).waitFor();await page.locator('dialog.curve-workspace').getByRole('button',{name:'关闭',exact:true}).click();await page.locator('dialog.story-panel').waitFor({state:'hidden'});assert.equal(await prose.inputValue(),body)
 await show('alignment');await locate('阿宁 · 正式场景关联');await page.locator(`[data-story-usage-id="${fixture.castId}"][data-story-usage-kind=sceneCharacter][data-located=true]`).waitFor();await structure().getByRole('button',{name:'骨架',exact:true}).click();await structure().getByRole('button',{name:'正文 · 第一章',exact:true}).click();await structure().waitFor({state:'hidden'});await page.waitForFunction(text=>document.querySelector('textarea.prose')?.value===text,before.primary.chapters[0].text)
 const after=await snapshots();assert.deepEqual(after.primary,before.primary);assert.deepEqual(after.other,saved.other)
 console.log('Passed same-Work curve/cast IDs and the registered D02 cross-manuscript chapter selection')
 await button('文稿').click();await page.getByRole('menuitem',{name:'小说文稿 · 乙稿',exact:true}).click();await page.waitForFunction(text=>document.querySelector('textarea.prose')?.value===text,body)
 await open();assert.equal(await prose.inputValue(),body);await show('structure','钥匙带海盐');await locate('已保存伏笔：钥匙带海盐𠮷');await page.locator(`[data-clue-id="${fixture.clueId}"][data-located=true]`).waitFor();await closeStructure();assert.equal(await prose.inputValue(),body);const reopened=await snapshots();assert.deepEqual(reopened.primary,before.primary);assert.deepEqual(reopened.other,saved.other)
 console.log('Passed real SQLite reopen and exact second-manuscript diagnostics with both bodies preserved')
},{testName:'narrative_diagnostics::tests::studio_documents_transport',startupTimeoutMs:900000})
