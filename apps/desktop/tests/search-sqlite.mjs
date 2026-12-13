// Actual Rust/SQLite read service through a test-only stdio adapter; no HTTP,
// credentials, project paths, browser authority or Windows UI claims.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createInterface } from 'node:readline'
import { build } from 'vite'
import { chromium } from 'playwright'
const native=spawn('cargo',['test','--locked','--manifest-path','src-tauri/Cargo.toml','project_search::tests::bridge','--','--ignored','--exact','--nocapture'],{stdio:['pipe','pipe','pipe']})
let diagnostics='';native.stderr.on('data',data=>{diagnostics+=data.toString();if(diagnostics.length>10000)diagnostics=diagnostics.slice(-10000)})
const pending=new Map();let sequence=0;let resolveReady,rejectReady
const ready=new Promise((resolve,reject)=>{resolveReady=resolve;rejectReady=reject})
const lines=createInterface({input:native.stdout})
lines.on('line',line=>{const at=line.indexOf('VSS_SEARCH_BRIDGE ');if(at<0)return;const value=JSON.parse(line.slice(at+18));if(value.ready){resolveReady(value.scope);return}const operation=pending.get(value.id);if(!operation)return;pending.delete(value.id);if(value.error)operation.reject(value.error);else operation.resolve(value.value)})
native.on('exit',code=>{const error=new Error(`native test exited ${code}: ${diagnostics}`);rejectReady(error);for(const entry of pending.values())entry.reject(error)})
function call(command,args={}){return new Promise((resolve,reject)=>{const id=++sequence;pending.set(id,{resolve,reject});native.stdin.write(JSON.stringify({id,command,args})+'\n')})}
const semantic=process.env.VSS_SEARCH_SEMANTIC==='1'
let browser
let holdCommand=null,releaseHeld=null,notifyHeld=null
let held=new Promise(resolve=>{notifyHeld=resolve})
async function controlledCall(command,args){const result=await call(command,args);if(command===holdCommand){holdCommand=null;notifyHeld();await new Promise(resolve=>{releaseHeld=resolve})}return result}
try{
 const scope=await ready
 const {output}=await build({configFile:false,envDir:false,publicDir:false,logLevel:'warn',build:{write:false,minify:false,cssCodeSplit:false,rolldownOptions:{input:'tests/search-fixture.tsx',output:{format:'iife'}}}})
 browser=await chromium.launch({headless:true,executablePath:process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH??process.env.VSS_SCENE_BROWSER})
 const page=await browser.newPage({viewport:{width:1190,height:820}});page.setDefaultTimeout(15000);const errors=[];page.on('pageerror',e=>errors.push(e.message));await page.route('**/*',route=>route.abort());await page.exposeFunction('searchCall',controlledCall)
 await page.setContent('<!doctype html><meta charset="utf-8"><div id="root"></div>');await page.evaluate(({scope,semantic})=>{window.searchScope=scope;window.searchSemantic=semantic;if(!crypto.randomUUID)crypto.randomUUID=()=> 'xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx'.replace(/[xy]/g,c=>{const n=crypto.getRandomValues(new Uint8Array(1))[0]&15;return (c==='x'?n:(n&3)|8).toString(16)})},{scope,semantic})
 await page.addStyleTag({content:output.find(file=>file.fileName.endsWith('.css')).source});await page.addScriptTag({content:output.find(file=>file.type==='chunk'&&file.isEntry).code})
 const button=name=>page.getByRole('button',{name,exact:true});const results=page.getByRole('list',{name:'搜索结果'});const nav=()=>page.locator('#navigation').evaluate(el=>JSON.parse(el.textContent));
 if(semantic){
 await page.getByRole('heading',{name:'跨作品与世界关系检索',exact:true}).waitFor()
 await page.getByLabel('查找文字',{exact:true}).fill('共同灯塔别名');await page.waitForFunction(()=>!Array.from(document.querySelectorAll('button')).find(b=>b.textContent==='搜索')?.disabled);await button('搜索').click();await results.waitFor()
 await results.getByRole('button').filter({hasText:'作品 · 异乡归途'}).click();await page.getByLabel('匹配路径',{exact:true}).waitFor();assert.match(await page.getByLabel('匹配路径',{exact:true}).innerText(),/人物别名/);await button('打开关系目标').click();await page.waitForFunction(id=>JSON.parse(document.querySelector('#navigation').textContent)?.id===id,scope.relatedWorkId)
 await button('打开原始命中').click();await page.waitForFunction(id=>JSON.parse(document.querySelector('#navigation').textContent)?.id===id,scope.characterId);await button('打开第 1 步目标').click();await page.waitForFunction(id=>JSON.parse(document.querySelector('#navigation').textContent)?.id===id,scope.relatedWorkId)
 console.log('PASS alias evidence, cross-work business path, seed and step targets freshly resolved')
 await page.getByLabel('查找文字',{exact:true}).fill('共同灯塔港');await page.getByLabel('类型',{exact:true}).selectOption('world');await button('搜索').click();await results.waitFor();await results.getByRole('button').filter({hasText:'世界 · 平行海岸'}).click();const path=page.getByLabel('匹配路径',{exact:true});assert.match(await path.innerText(),/设定关系/);assert.match(await path.innerText(),/关联世界/);await button('打开关系目标').click();await page.waitForFunction(id=>JSON.parse(document.querySelector('#navigation').textContent)?.id===id,scope.otherWorldId)
 if(process.env.VSS_SEARCH_SHOT)await page.screenshot({path:process.env.VSS_SEARCH_SHOT,fullPage:true})
 await page.getByLabel('关联世界',{exact:true}).selectOption({label:'共同灯塔世界'});await button('搜索').click();await results.waitFor();assert.equal(await results.getByRole('button').filter({hasText:'世界 · 平行海岸'}).count(),0)
 console.log('PASS explicit two-step cross-world evidence and entire-path World scope')
 await page.getByLabel('关联世界',{exact:true}).selectOption('');await button('搜索').click();await results.waitFor();await results.getByRole('button').filter({hasText:'世界 · 平行海岸'}).click();await call('changeSemanticEdge');await button('打开关系目标').click();await page.getByRole('alert').waitFor();assert.match(await page.getByRole('alert').innerText(),/内容已变化/)
 await button('返回搜索前的文档').click();await page.waitForFunction(id=>JSON.parse(document.querySelector('#navigation').textContent)?.id===id,scope.documentId);assert.equal((await nav()).id,scope.documentId);assert.equal((await nav()).revision,2);await button('关闭搜索').click();await page.getByText('搜索已关闭',{exact:true}).waitFor();assert.equal(await call('cacheCount'),0);assert.deepEqual(errors,[])
 console.log('PASS changed semantic edge blocked, original return target and cached evidence released')

 }else{
 await page.getByLabel('查找文字',{exact:true}).fill('共同灯塔');await page.waitForFunction(()=>!Array.from(document.querySelectorAll('button')).find(b=>b.textContent==='搜索')?.disabled);await button('搜索').click();await results.waitFor();assert.ok(await results.getByRole('button').count()>7)
 const body=results.getByRole('button').filter({hasText:'正文 ·'}).first();await body.click();await button('打开准确命中').click();await page.waitForFunction(()=>JSON.parse(document.querySelector('#navigation').textContent)?.kind==='text');const target=await nav();assert.equal(target.context.documentId,scope.documentId);assert.deepEqual(target.selection,{field:'text',start:4,end:8,text:'共同灯塔'});assert.match(target.sha256,/^[0-9a-f]{64}$/)
 await page.getByRole('button',{name:/^所在文档 ·/}).click();await page.waitForFunction(()=>JSON.parse(document.querySelector('#navigation').textContent)?.kind==='document');assert.equal((await nav()).id,scope.documentId)
 console.log('PASS real SQLite capture, exact LF/UTF-16 resolve, references and fresh follow')
 await call('changeBody');await button('打开准确命中').click();await page.getByRole('alert').waitFor();assert.match(await page.getByRole('alert').innerText(),/内容已变化/);assert.equal((await nav()).kind,'document')
 await button('取消并释放').click();assert.equal(await call('cacheCount'),0);assert.equal(await results.count(),0)
 await button('搜索').click();await results.waitFor();await page.getByLabel('类型',{exact:true}).selectOption('timeline');await page.getByLabel('关联世界',{exact:true}).selectOption({label:'共同灯塔世界'});await button('搜索').click();await results.waitFor();assert.equal(await results.getByRole('button').count(),2);await button('返回搜索前的文档').click();await page.waitForFunction(id=>JSON.parse(document.querySelector('#navigation').textContent)?.id===id,scope.documentId);assert.equal((await nav()).id,scope.documentId)
 await page.waitForFunction(({id,revision})=>{const value=JSON.parse(document.querySelector('#navigation').textContent);return value?.id===id&&value?.revision===revision},{id:scope.documentId,revision:3});assert.equal((await nav()).revision,3)
 console.log('PASS stale native evidence blocked, cache release, type/world filters and return target')
 await button('取消并释放').click();holdCommand='search';await button('搜索').click();await held;await button('取消并释放').click();assert.equal(await call('cacheCount'),0);releaseHeld();await page.waitForTimeout(100);assert.equal(await results.count(),0);assert.equal(await call('cacheCount'),0)
 console.log('PASS cancel purges native cache and late replies cannot repopulate React results')
 await button('搜索').click();await results.waitFor()
 await page.setViewportSize({width:600,height:800});assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth>innerWidth),false)
 await button('关闭搜索').click();await page.getByText('搜索已关闭',{exact:true}).waitFor();assert.equal(await call('cacheCount'),0);assert.deepEqual(errors,[]);console.log('PASS narrow layout, close/unmount content release and no browser errors')
 }
}finally{await browser?.close();native.stdin.end();native.kill();lines.close()}
