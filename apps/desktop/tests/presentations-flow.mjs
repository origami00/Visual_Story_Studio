// Actual React invoke adapters -> fixed stdio transport -> actual native Rust/SQLite.
// This is Linux Chromium domain integration, not Windows Tauri/NTFS evidence.
import {spawn} from 'node:child_process'
import {createInterface} from 'node:readline'
import {build} from 'vite'
import {chromium} from 'playwright'
import assert from 'node:assert/strict'
const child=spawn('cargo',['test','--locked','--manifest-path','src-tauri/Cargo.toml','presentations::tests::chromium_transport','--','--ignored','--nocapture','--exact'],{stdio:['pipe','pipe','inherit']})
const pending=new Map();let sequence=0,resolveReady,rejectReady,loseNext=false
const ready=new Promise((a,b)=>{resolveReady=a;rejectReady=b});const ended=new Promise(resolve=>child.once('close',code=>{rejectReady(new Error('Rust fixture exited'));for(const p of pending.values())p.reject(new Error('Rust fixture exited'));resolve(code)}))
createInterface({input:child.stdout}).on('line',line=>{const i=line.indexOf('VSS_USAGE ');if(i<0)return;const v=JSON.parse(line.slice(i+10));if(v.ready){resolveReady(v);return}pending.get(v.id)?.resolve(v);pending.delete(v.id)})
const request=(command,args={})=>new Promise((resolve,reject)=>{const id=++sequence;pending.set(id,{resolve,reject});child.stdin.write(JSON.stringify({id,command,args})+'\n')})
let browser,page
try {
 await ready
 const {output}=await build({configFile:false,envDir:false,publicDir:false,logLevel:'warn',build:{write:false,minify:false,assetsInlineLimit:1e9,cssCodeSplit:false,rolldownOptions:{input:'tests/presentations-fixture.tsx',output:{format:'esm'}}}})
 browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_PATH||'/usr/bin/chromium'})
 page=await browser.newPage({viewport:{width:1380,height:900}});page.setDefaultTimeout(12000)
 const errors=[];page.on('pageerror',e=>errors.push(e.message));const calls=[]
 await page.exposeFunction('nativeCommand',async(command,args)=>{calls.push({command,args});const response=await request(command,args);if(command==='mutate_story_usage'&&loseNext&&!response.error){loseNext=false;return {error:'MIGRATION_COMMIT_UNKNOWN'}}return response})
 await page.route('**/*',route=>route.fulfill({contentType:'text/html',body:'<!doctype html><html><meta charset="utf-8"><div id="root"></div></html>'}));await page.goto('https://synthetic-usage.test')
 await page.evaluate(()=>{window.__TAURI_INTERNALS__={invoke:async(command,args={})=>{const r=await window.nativeCommand(command,args);if(r.error)throw r.error;return r.value}}})
 for(const css of output.filter(v=>v.fileName.endsWith('.css')))await page.addStyleTag({content:css.source})
 await page.addScriptTag({type:'module',content:output.find(v=>v.type==='chunk'&&v.isEntry).code})
 const button=name=>page.getByRole('button',{name,exact:true});const form=name=>page.getByRole('dialog',{name,exact:true})
 await button('新增呈现').click();let modal=form('新增事件呈现');await modal.getByLabel('呈现方式').fill('信中回忆');await modal.getByLabel('呈现说明').fill('保留分行\n🌊')
 await modal.press('Escape');await modal.getByText('关闭后将丢弃本次修改。').waitFor();const before=calls.filter(c=>c.command==='mutate_story_usage').length
 await modal.getByRole('button',{name:'继续编辑',exact:true}).click();assert.equal(calls.filter(c=>c.command==='mutate_story_usage').length,before);assert.equal(await modal.getByLabel('呈现说明').inputValue(),'保留分行\n🌊')
 await modal.getByRole('button',{name:'保存到项目',exact:true}).click();await modal.waitFor({state:'hidden'});await button('编辑呈现').waitFor()
 await button('新增呈现').click();modal=form('新增事件呈现');await modal.getByLabel('呈现方式').fill('现场');await modal.getByRole('button',{name:'保存到项目',exact:true}).click();await modal.waitFor({state:'hidden'});assert.equal(await button('编辑呈现').count(),2)
 await button('建立激励事件档案').click();modal=form('激励事件档案');await modal.locator('select').first().selectOption({index:1});await modal.getByLabel('初始平衡').fill('渡口值班');await modal.getByLabel('打破平衡').fill('收到匿名来信');await modal.getByLabel('新的欲望').fill('找到写信人');await modal.getByRole('button',{name:'保存到项目',exact:true}).click();await modal.waitFor({state:'hidden'})
 await button('重开合成项目').click();await button('编辑激励事件').waitFor();assert.equal(await button('编辑呈现').count(),2);await page.getByText('收到匿名来信',{exact:true}).waitFor()
 console.log('Passed real event panel: multiple presentations, incident profile, discard protection, SQLite reopen')
 await button('打开场序工作区').click();let workspace=form('故事骨架');await workspace.getByRole('button',{name:'场序',exact:true}).click();await workspace.getByLabel('场景层级').selectOption({label:'场'})
 await workspace.getByRole('button',{name:'关联人物',exact:true}).click();modal=form('关联场景人物');await modal.getByLabel('场景人物说明').fill('守夜人');await modal.getByRole('button',{name:'保存到项目',exact:true}).click();await modal.waitFor({state:'hidden'});await workspace.getByText('守夜人',{exact:true}).waitFor();assert.equal(await workspace.getByRole('button',{name:'编辑呈现',exact:true}).count(),2)
 const goal=workspace.getByLabel('目标',{exact:true});await goal.fill('找到失主');await workspace.getByRole('button',{name:'保存场景',exact:true}).click();await page.waitForFunction(()=>!document.querySelector('.sc-side textarea:disabled'))
 await workspace.getByRole('button',{name:'关闭',exact:true}).click();await button('重开合成项目').click();await button('打开场序工作区').click();workspace=form('故事骨架');await workspace.getByRole('button',{name:'场序',exact:true}).click();await workspace.getByLabel('场景层级').selectOption({label:'场'});await workspace.getByText('守夜人',{exact:true}).waitFor();assert.equal(await workspace.getByRole('button',{name:'编辑呈现',exact:true}).count(),2);assert.equal(await workspace.getByLabel('目标',{exact:true}).inputValue(),'找到失主')
 await workspace.getByRole('button',{name:'关闭',exact:true}).click();await button('打开事件面板').click();await button('编辑呈现').first().click();modal=form('编辑事件呈现');await modal.getByLabel('呈现说明').fill('响应丢失仍只保存一次');loseNext=true;await modal.getByRole('button',{name:'保存到项目',exact:true}).click();await modal.getByText('保存结果尚未确认。请点再次核对保存，系统会重用原保存标识。',{exact:true}).waitFor();assert.equal(await modal.getByLabel('呈现说明').isDisabled(),true);await modal.getByRole('button',{name:'再次核对保存',exact:true}).click();await modal.waitFor({state:'hidden'});
 const retries=calls.filter(c=>c.command==='mutate_story_usage').slice(-2);assert.deepEqual(retries[0].args.request,retries[1].args.request)
 await button('编辑呈现').first().click();modal=form('编辑事件呈现');await modal.getByLabel('呈现说明').fill('并发后保留的输入');
 const fixture=(await request('story_fixture')).value;const pid=fixture.project.id,did=fixture.project.works[0].documentId;const live=(await request('read_story_usage',{projectId:pid,documentId:did})).value;const row=live.presentations[0];
 const external=await request('mutate_story_usage',{request:{projectId:pid,documentId:did,expectedSnapshot:live.snapshot,commandId:crypto.randomUUID(),action:{kind:'editPresentation',id:row.id,revision:row.revision,fields:{presentationType:row.presentationType,viewpointCharacterId:row.viewpointCharacterId,revealOrder:row.revealOrder,isPrimary:row.isPrimary,description:'外部最新说明'}}}});assert.ok(!external.error)
 await modal.getByRole('button',{name:'保存到项目',exact:true}).click();await modal.getByRole('alert').filter({hasText:'叙事关联已变化'}).waitFor();assert.equal(await modal.getByLabel('呈现说明').inputValue(),'并发后保留的输入');await modal.getByRole('button',{name:'读取最新关联',exact:true}).click();await modal.getByText('外部最新说明',{exact:true}).waitFor();await modal.getByRole('button',{name:'保存到项目',exact:true}).click();await modal.waitFor({state:'hidden'});await page.getByText('并发后保留的输入',{exact:true}).waitFor()
 console.log('Passed real concurrent revision comparison and lost response receipt retry')
 await page.setViewportSize({width:760,height:550});assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth>innerWidth),false);if(process.env.VSS_USAGE_EVIDENCE_IMAGE)await page.screenshot({path:process.env.VSS_USAGE_EVIDENCE_IMAGE})
 assert.deepEqual(errors,[])
 console.log('Passed real scene panel: canonical cast, preserved duplicate event presentations, scene save and SQLite reopen;',calls.length,'native requests')
} catch(e){console.error(await page?.locator('body').innerText().catch(()=>'(closed)'));throw e}finally{await browser?.close();child.stdin.end();assert.equal(await ended,0)}
