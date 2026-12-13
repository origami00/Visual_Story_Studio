import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'
await runStudio(async({page,commands,open})=>{
 const button=name=>page.getByRole('button',{name,exact:true});const field=name=>page.getByRole('textbox',{name,exact:true})
 const prose=page.locator('textarea.prose');const original='独立文稿保留原文𠮷。';const novel='小说变体的独立原作。';const adapted='剧本改编后保留这段动作𠮷。'
 await page.evaluate(()=>{const send=window.testCommand;window.testCommand=async(command,args)=>{const reply=await send(command,args);if(command==='create_node_screenplay'&&!reply.error)window.nodeScriptProof=reply.value;if(command==='list_node_screenplays'&&!reply.error)window.nodeLifeProof=reply.value;return reply}})
 await prose.fill(original);await page.getByTestId('open-story').click();await button('选择模板').click();await button('创建并使用模板').click()
 for(const [i,name] of ['第一幕','出发','站台'].entries()){await button(i?'新建子节点':'新建根节点').click();await field('节点名称').fill(name);await button('保存节点').click();await page.locator('.node-choice').filter({hasText:name}).waitFor()}
 await button('关闭').click()
 async function documents(name){await button('文稿').click();await page.getByRole('menuitem',{name,exact:true}).click()}
 async function variants(select=true){await documents('正文变体');if(select)await page.getByLabel('故事节点').selectOption({label:'站台'})}
 async function manage(select=true){await variants(select);await button('节点剧本管理').click();await page.getByRole('heading',{name:'节点剧本管理',exact:true}).waitFor();await page.getByText('正在读取已保存的节点剧本…',{exact:true}).waitFor({state:'hidden'})}
 async function back(){await button('返回正文变体').click();await button('返回作品').click();await prose.waitFor()}
 await variants();await button('新建变体').click();await field('变体名称').fill('江畔原作');await button('创建').click();await field('变体正文').fill(novel);await button('保存正文').click();await button('新建剧本版').click();await field('剧本名称').fill('站台改编');await page.getByRole('checkbox',{name:'复制已保存的正文作为动作段落'}).check();await button('创建并打开剧本').click()
 const action=page.locator('textarea[data-sp-key]').first();await action.waitFor();await action.fill(adapted);await button('保存剧本').click();await button('关闭剧本').click();assert.equal(await prose.inputValue(),original)
 const script=await page.evaluate(()=>window.nodeScriptProof)
 await manage();const target=await page.evaluate(id=>window.nodeLifeProof.entries.find(e=>e.documentId===id),script.documentId);assert.ok(target);const row=()=>page.locator(`[data-node-script-id="${script.documentId}"]`)
 await row().getByRole('button',{name:'归档剧本',exact:true}).click();await button('确认归档剧本').click();await page.locator(`[data-node-script-id="${script.documentId}"][data-archived=true]`).waitFor();await back();assert.equal(await prose.inputValue(),original)
 await button('文稿').click();assert.equal(await page.getByRole('menuitem',{name:'打开剧本 · 站台改编',exact:true}).count(),0);await button('文稿').click()
 console.log('Passed native script archive and refreshed active-document menu with prose preserved')
 await page.getByTestId('open-story').click();let structure=page.locator('dialog.structure-workspace');await structure.locator(`[data-structure-id="${target.nodeId}"] .node-choice`).click();await structure.getByRole('button',{name:'归档',exact:true}).click();await button('确认归档').click();await structure.getByRole('button',{name:'关闭',exact:true}).click()
 await manage(false);await button('已归档剧本').click();await row().waitFor();assert.equal(await row().getByRole('button',{name:'还原剧本',exact:true}).isDisabled(),true);await row().getByText('请先在故事骨架还原「站台」。',{exact:true}).waitFor();await back()
 await page.getByTestId('open-story').click();structure=page.locator('dialog.structure-workspace');await structure.getByRole('button',{name:'已归档',exact:true}).click();await structure.locator(`[data-structure-id="${target.nodeId}"] .node-choice`).click();await structure.getByRole('button',{name:'恢复节点',exact:true}).click();await button('确认恢复').click();await structure.getByRole('button',{name:'关闭',exact:true}).click()
 await manage();await button('已归档剧本').click();await row().getByRole('button',{name:'还原剧本',exact:true}).click();await button('确认还原剧本').click();await page.locator(`[data-node-script-id="${script.documentId}"][data-archived=false]`).waitFor();await button('返回正文变体').click();assert.equal(await field('变体正文').inputValue(),novel);await button('站台改编').click();assert.equal(await action.inputValue(),adapted);await button('剧本历史').click();await button('第 1 次记录 · 初稿').click();assert.equal(await page.locator('.creative-recovery-preview').innerText(),novel);await page.getByRole('dialog',{name:'剧本历史',exact:true}).getByRole('button',{name:'关闭对话框',exact:true}).click();await button('关闭剧本').click();assert.equal(await prose.inputValue(),original)
 console.log('Passed explicit node archive/restore prerequisite and original script/novel/history identities')
 await open();assert.equal(await prose.inputValue(),original);await manage();await row().getByRole('button',{name:'归档剧本',exact:true}).click();await page.evaluate(()=>{const send=window.testCommand;window.testCommand=async(command,args)=>{const reply=await send(command,args);if(command==='mutate_node_screenplay_lifecycle'){window.testCommand=send;return {error:'MIGRATION_COMMIT_UNKNOWN'}}return reply}});await button('确认归档剧本').click();await button('重试未确认操作').waitFor();await page.evaluate(()=>window.synthetic.close());assert.equal(await page.evaluate(()=>window.synthetic.closed),false);await button('重试未确认操作').click();await page.waitForFunction(()=>window.synthetic.closed)
 assert.equal(commands.filter(c=>c==='mutate_node_screenplay_lifecycle').length,4)
 console.log('Passed real reopen, unknown archive acknowledgement, exact-request replay and guarded close')
},{timeoutMs:20000,startupTimeoutMs:900000})
