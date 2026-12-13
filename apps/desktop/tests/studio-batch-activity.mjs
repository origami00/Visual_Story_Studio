import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'
import {desktopSchema} from './development-lineage.mjs'

// Both fixtures pass the public business JSON parser, confirmation, real batch
// producers and SQLite receipts. UI then edits through the ordinary Writer.
const original='合成字稿。灯塔亮了。𠮷\n下文保留。'
const replacement='合成批次扩写十字材料𠮷🌊' // +8 non-whitespace scalars, not a neutral replacement.
const changed=original.replace('灯塔亮了',replacement)
const append='作者新写𠮷🌙。 \n\t' // 7 non-whitespace scalars; then remove 作者 (2).
const failures=[]
for(const reversed of [false,true]){
 const label=reversed?'batch + revert':'batch forward'
 const reports=[],saves=[]
 try{
  await runStudio(async({page,open,commands,schema})=>{
   assert.equal(schema,desktopSchema)
   const button=name=>page.getByRole('button',{name,exact:true})
   const prose=page.getByRole('textbox',{name:'正文',exact:true})
   const stats=page.getByRole('dialog',{name:'写作统计',exact:true})
   const base=reversed?original:changed
   const saved=base+append,final=saved.replace('作者','')
   assert.equal(await prose.inputValue(),base)
   async function showStats(stage,day,session,count){
    const prior=reports.length
    await button('视图').click();await page.getByRole('menuitem',{name:'写作统计',exact:true}).click();await stats.waitFor()
    await page.waitForFunction(()=>[...document.querySelectorAll('dialog[aria-label="写作统计"] button')].some(button=>button.textContent==='刷新统计'&&!button.disabled))
    assert.ok(reports.length>prior,'the UI must request trusted native activity')
    const reply=reports.at(-1)
    assert.equal(reply.error,undefined,`${label} ${stage}: writing_activity returned ${reply.error}; UI: ${await stats.getByRole('alert').allTextContents()}`)
    assert.equal(reply.value.dayComplete,true);assert.equal(reply.value.sessionComplete,true)
    assert.ok(Array.isArray(reply.value.operations))
    assert.equal(reply.value.query.expectedRevision,stage==='initial'?(reversed?4:3):saves.at(-1))
    const rows=stats.getByRole('table',{name:'写作记录',exact:true}).getByRole('row')
    const numbers=async index=>(await rows.nth(index).getByRole('cell').allTextContents()).map(text=>Number(text.replaceAll(',','')))
    assert.deepEqual(await numbers(1),day,`${label} ${stage} daily: added/removed/net/saves`)
    assert.deepEqual(await numbers(2),session,`${label} ${stage} session: added/removed/net/saves`)
    assert.equal(Number((await stats.getByTestId('stats-work-count').innerText()).replaceAll(',','')),count)
    const ids=reply.value.operations.map(row=>row.commandId)
    assert.equal(new Set(ids).size,ids.length,'verified operation receipts must not be counted twice')
    assert.ok(!JSON.stringify(reply.value).includes(original),'activity never returns prose')
    if(stage==='reopened'){await stats.getByRole('table',{name:'写作记录',exact:true}).scrollIntoViewIfNeeded();await page.screenshot({path:`/tmp/vss-batch-activity-${reversed?'reversed':'forward'}.png`})}
    await stats.getByRole('button',{name:'关闭写作统计',exact:true}).click();await stats.waitFor({state:'detached'})
   }
   async function save(text,expectedSaves){
    await prose.fill(text);await prose.press('ControlOrMeta+s')
    await page.waitForFunction(()=>!!document.querySelector('.disk-format.clean')&&!document.querySelector('.stage')?.inert)
    assert.equal(saves.length,expectedSaves)
    assert.equal(await prose.inputValue(),text)
   }
   async function history(name,text){
    const panel=page.getByTestId('history-pane')
    if(!await panel.isVisible())await page.getByTestId('open-history').click()
    const row=page.getByTestId('history-row').filter({hasText:name});await row.click()
    await page.waitForFunction(text=>document.querySelector('[data-testid="history-preview"]')?.textContent===text,text)
    assert.equal(await row.count(),1)
    assert.equal(await prose.inputValue(),final,'viewing a system history row never replaces the author draft')
   }
   // A real saved baseline exists. Unknown/invalid history must fail, not become zero.
   await showStats('initial',[16,0,16,1],[0,0,0,0],reversed?16:24)
   await save(saved,1)
   await showStats('author append',[23,0,23,2],[7,0,7,1],reversed?23:31)
   await save(final,2)
   await showStats('author delete',[23,2,21,3],[7,2,5,2],reversed?21:29)
   await history('Codex 批量修改',changed)
   if(reversed)await history('Codex 批量撤销',original)
   await open() // close/reopen the SQLite connection; new Writer session.
   assert.equal(await prose.inputValue(),final)
   await showStats('reopened',[23,2,21,3],[0,0,0,0],reversed?21:29)
   await history('Codex 批量修改',changed)
   if(reversed)await history('Codex 批量撤销',original)
   assert.equal(commands.filter(command=>command==='save_document').length,2)
   assert.equal(commands.filter(command=>command==='restore_version').length,0)
   const persistence=await page.evaluate(()=>JSON.stringify([localStorage,sessionStorage]))
   assert.ok(!persistence.includes(original)&&!persistence.includes(replacement),'no batch prose in browser persistence')
   await page.screenshot({path:`/tmp/vss-batch-activity-${reversed?'reversed':'forward'}-history.png`})
   console.log(`PASS ${label}: native verified activity, system excluded, author +7/-2, daily saves 3, session saves 2, reopened session zero and readable history`)
  },{
   testName:`business_api::batch::tests::revert_tests::batch_activity_${reversed?'reversed':'forward'}`,
   timeoutMs:30000,startupTimeoutMs:900000,
   afterReply:(command,reply)=>{if(command==='writing_activity')reports.push(reply);if(command==='save_document'&&!reply.error)saves.push(reply.value)},
  })
 }catch(error){console.error(`FAIL ${label}: ${error.message}`);failures.push(error)}
}
if(failures.length)throw new AggregateError(failures,'Native batch activity regression failed')
