// Real Studio React routes + actual native merge/history service and persisted
// SQLite reopen. The stdio fixture does not impersonate Windows pins or Tauri.
import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'
await runStudio(async({page,open,commands})=>{
 page.setDefaultTimeout(20000)
 const button=name=>page.getByRole('button',{name,exact:true}),prose=page.locator('textarea.prose')
 const base='甲乙丙丁\n🎬尾',incoming='甲乙丙右\n🎬尾',left='左乙丙丁\n🎬尾',merged='左乙丙右\n🎬尾'
 async function save(text){await prose.fill(text);await page.keyboard.press('Control+s');await page.locator('.save-state.clean').waitFor()}
 async function name(text){await page.locator('button.tool[aria-label="创建命名版本"]').click();const dialog=page.getByRole('dialog',{name:'创建命名版本',exact:true});await dialog.getByTestId('name-input').fill(text);await dialog.getByTestId('history-confirm').click();await dialog.waitFor({state:'hidden'})}
 const documents=async label=>{await button('文稿').click();await page.getByRole('menuitem',{name:label,exact:true}).click()}
 await save(base);await name('共同基线');await save(incoming);await name('输入版本');await save(base);await save(left)
 await documents('高级版本');await page.getByRole('heading',{name:'共同基线',exact:true}).waitFor()
 const baseSource=page.getByLabel('共同基线记录',{exact:true}),rightSource=page.getByLabel('输入版本记录',{exact:true})
 const option=async(select,text)=>select.locator('option').filter({hasText:text}).getAttribute('value')
 await baseSource.selectOption(await option(baseSource,'共同基线'));await rightSource.selectOption(await option(rightSource,'输入版本'))
 await button('生成三方合并计划').click();await page.getByText('冲突 0 处，待解决 0 处。',{exact:true}).waitFor()
 await page.getByLabel('我已确认所选共同基线与派生关系',{exact:true}).check();await button('预览完整合并结果').click();await page.waitForFunction(text=>document.querySelector('[aria-label="完整合并结果"]')?.textContent===text,merged)
 await page.evaluate(()=>{
  const send=window.testCommand;window.mergeAttempts=[];let first=true
  window.testCommand=async(cmd,args)=>{if(cmd!=='merge_commit')return send(cmd,args);window.mergeAttempts.push(structuredClone(args.request));const reply=await send(cmd,args);if(first){first=false;return{error:'MIGRATION_COMMIT_UNKNOWN'}}return reply}
 })
 await page.getByLabel('我已核对预览结果，保存为新历史',{exact:true}).check();await button('追加保存合并结果').click();await button('重试未确认保存').waitFor();await button('重试未确认保存').click();await prose.waitFor();assert.equal(await prose.inputValue(),merged)
 const attempts=await page.evaluate(()=>window.mergeAttempts);assert.equal(attempts.length,2);assert.deepEqual(attempts[0],attempts[1])
 await open();assert.equal(await prose.inputValue(),merged)
 if(!await page.getByTestId('history-pane').isVisible())await page.getByTestId('open-history').click();await page.getByTestId('history-row').filter({hasText:'共同基线'}).click();await page.waitForFunction(text=>document.querySelector('[data-testid=history-preview]')?.textContent===text,base)
 await page.getByTestId('history-restore').click();await page.getByRole('dialog',{name:'恢复历史版本',exact:true}).getByTestId('history-confirm').click();await page.getByRole('dialog',{name:'恢复历史版本',exact:true}).waitFor({state:'hidden'});assert.equal(await prose.inputValue(),base)
 await open();assert.equal(await prose.inputValue(),base)
 assert.ok(commands.includes('merge_preview'));assert.equal(commands.filter(cmd=>cmd==='merge_commit').length,2);assert.ok(commands.includes('restore_version'));assert.ok(commands.filter(cmd=>cmd==='open_recent').length>=3)
 const browserData=await page.evaluate(()=>JSON.stringify([localStorage,sessionStorage]));assert.ok(!browserData.includes(merged))
})
