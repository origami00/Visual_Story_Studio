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
// A second independent project exercises the two newer aggregate formats.
await runStudio(async({page,open,commands})=>{
 page.setDefaultTimeout(25000)
 const button=name=>page.getByRole('button',{name,exact:true}),click=name=>button(name).click(),field=name=>page.getByRole('textbox',{name,exact:true})
 const documents=async name=>{await click('文稿');await page.getByRole('menuitem',{name,exact:true}).click()}
 const prose=page.locator('textarea.prose'),original='独立正文保留在原文稿。',source='合成节点来源原稿。',script='节点剧本动作。'
 await prose.fill(original);await page.getByTestId('open-story').click();await click('选择模板');await click('创建并使用模板')
 for(const [i,name]of['第一幕','出发','站台'].entries()){await click(i?'新建子节点':'新建根节点');await field('节点名称').fill(name);await click('保存节点');await page.locator('.node-choice').filter({hasText:name}).waitFor()}
 await click('关闭');await documents('正文变体');await page.getByLabel('故事节点').selectOption({label:'站台'});await click('新建变体');await field('变体名称').fill('归档源稿');await click('创建');await field('变体正文').fill(source);await click('保存正文');await click('新建剧本版');await field('剧本名称').fill('归档节点剧本');await page.getByRole('checkbox',{name:'复制已保存的正文作为动作段落'}).check();await click('创建并打开剧本')
 const action=page.locator('textarea[data-sp-key]').first();await action.fill(script);await click('保存剧本');await click('历史归档副本')
 async function archive({returnLabel,body,arrangement=false}){
  const d=page.getByRole('dialog',{name:'历史归档副本',exact:true});await d.locator('.history-pack-list input').first().check();await d.getByRole('button',{name:'核验并预览历史包',exact:true}).click();await d.getByRole('heading',{name:'生成预览',exact:true}).waitFor();await d.getByRole('checkbox',{name:'我已核对归档范围，另存独立副本'}).check();await d.getByRole('button',{name:'选择位置并生成归档副本',exact:true}).click();await d.getByText('归档副本已保存：Synthetic/history.vsshist',{exact:true}).waitFor();await d.getByRole('button',{name:'原生选择并核验历史包',exact:true}).click();await d.getByLabel('包内版本').waitFor();await d.getByRole('button',{name:'与当前登记项目版本比对',exact:true}).click();await d.getByText('包内版本、父链及对应事务证据与当前登记项目一致。',{exact:true}).waitFor();const v=d.getByLabel('包内版本');await v.selectOption(await v.locator('option').filter({hasText:'所选版本'}).first().getAttribute('value'))
  if(arrangement){await d.getByLabel('归档编排',{exact:true}).waitFor();assert.equal(await d.getByLabel('归档正文').count(),0);assert.ok((await d.getByLabel('归档编排').innerText()).includes('没有封存当时正文'))}else{await d.getByRole('button',{name:'action',exact:true}).click();await page.waitForFunction(text=>document.querySelector('[aria-label="归档正文"]')?.textContent===text,body)}
  await d.getByRole('button',{name:returnLabel,exact:true}).click();await d.waitFor({state:'hidden'})
 }
 await archive({returnLabel:'返回剧本',body:script});assert.equal(await action.inputValue(),script)
 // A local panel close queued during a transport wait must not become a native window exit.
 // The list has not reached Rust; no native Job exists, so cancellation returns false.
 // This checks UI intent only, not Windows native cancellation/handle behaviour.
 await page.evaluate(()=>{const send=window.testCommand;window.testCommand=(cmd,args)=>cmd==='cancel_export'?Promise.resolve({value:false}):cmd==='history_pack_list'?new Promise(resolve=>{window.releaseHistoryList=()=>{window.testCommand=send;send(cmd,args).then(resolve)}}):send(cmd,args)})
 await click('历史归档副本');const waiting=page.getByRole('dialog',{name:'历史归档副本',exact:true});await waiting.getByRole('button',{name:'返回剧本',exact:true}).waitFor();assert.equal(await waiting.getByRole('button',{name:'返回剧本',exact:true}).isDisabled(),true)
 await waiting.locator('.history-pack').dispatchEvent('keydown',{ctrlKey:true,code:'KeyW',key:'w',bubbles:true});await page.evaluate(()=>window.releaseHistoryList());await waiting.waitFor({state:'hidden'});assert.equal(await action.inputValue(),script);assert.equal(await page.evaluate(()=>window.synthetic.closed),false);assert.ok(await page.evaluate(()=>window.synthetic.calls.includes('cancel_export')))
 await click('关闭剧本');assert.equal(await prose.inputValue(),original)
 await documents('跨版本组稿');await field('文档名称').fill('只保留编排的归档');await click('加入 站台 · 归档源稿');await click('保存组稿');await click('历史归档副本');await archive({returnLabel:'返回组稿',arrangement:true});assert.equal(await page.locator('.assembly-preview article section > div').first().textContent(),source)
 await click('返回作品');await open();assert.equal(await prose.inputValue(),original);await documents('打开剧本 · 归档节点剧本');assert.equal(await action.inputValue(),script)
 assert.ok(commands.filter(c=>c==='history_pack_preview').length>=2);assert.ok(commands.includes('create_node_screenplay'));assert.ok(commands.includes('save_assembly'))
})
