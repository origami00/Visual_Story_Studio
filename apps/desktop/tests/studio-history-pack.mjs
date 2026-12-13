// Actual Studio React + Rust/SQLite + compressed artifact written and reopened.
// OS picker and NTFS pins are outside this portable synthetic regression.
import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'
await runStudio(async({page,open,commands})=>{
 page.setDefaultTimeout(25000)
 const button=name=>page.getByRole('button',{name,exact:true}),prose=page.locator('textarea.prose')
 const body='归档甲 🎬\n'.repeat(100)
 async function save(text){await prose.fill(text);await page.keyboard.press('Control+s');await page.locator('.save-state.clean').waitFor()}
 async function name(text){await page.locator('button.tool[aria-label="创建命名版本"]').click();const d=page.getByRole('dialog',{name:'创建命名版本',exact:true});await d.getByTestId('name-input').fill(text);await d.getByTestId('history-confirm').click();await d.waitFor({state:'hidden'})}
 await save(body);await name('归档共同稿');await save(body+'更新');await name('归档更新稿')
 await button('文稿').click();await page.getByRole('menuitem',{name:'高级版本',exact:true}).click();await button('历史归档副本').click()
 const dialog=page.getByRole('dialog',{name:'历史归档副本',exact:true})
 await dialog.getByRole('checkbox').filter({visible:true}).first().waitFor()
 for(const title of ['归档共同稿','归档更新稿'])await dialog.locator('.history-pack-list label').filter({hasText:title}).getByRole('checkbox').check()
 await button('核验并预览历史包').click();await page.getByRole('heading',{name:'生成预览',exact:true}).waitFor()
 await dialog.getByLabel('我已核对归档范围，另存独立副本',{exact:true}).check();await button('选择位置并生成归档副本').click();await page.getByText('归档副本已保存：Synthetic/history.vsshist',{exact:true}).waitFor()
 await button('原生选择并核验历史包').click();await page.getByLabel('包内版本',{exact:true}).waitFor();await button('与当前登记项目版本比对').click();await page.getByText('包内版本、父链及对应事务证据与当前登记项目一致。',{exact:true}).waitFor()
 const versions=await page.getByLabel('包内版本').locator('option').allTextContents();assert.ok(versions.some(s=>s.includes('所选版本')));const selected=page.getByLabel('包内版本').locator('option').filter({hasText:'所选版本'}).first();await page.getByLabel('包内版本').selectOption(await selected.getAttribute('value'))
 await dialog.getByRole('button',{name:'第一章',exact:true}).click();await page.waitForFunction(text=>document.querySelector('[aria-label="归档正文"]')?.textContent===text,body)
 // Failure after beginning a new open may never resurrect the old package.
 await page.evaluate(()=>{const send=window.testCommand;window.testCommand=(cmd,args)=>cmd==='history_pack_open'?Promise.resolve({error:'HISTORY_PACK_INVALID'}):send(cmd,args)})
 await button('原生选择并核验历史包').click();await page.getByRole('alert').waitFor();assert.equal(await page.getByLabel('包内版本').count(),0);assert.equal(await page.getByLabel('归档正文').count(),0)
 await button('返回高级版本').click();await button('返回文稿').click();await button('确认退出并重读现稿').click();await prose.waitFor();assert.equal(await prose.inputValue(),body+'更新');await open();assert.equal(await prose.inputValue(),body+'更新')
 const storage=await page.evaluate(()=>JSON.stringify([localStorage,sessionStorage]));assert.ok(!storage.includes(body));
 assert.ok(commands.includes('history_pack_preview'));assert.ok(commands.includes('history_pack_write'));assert.ok(commands.includes('history_pack_compare'));assert.ok(commands.includes('history_pack_read'))
})
