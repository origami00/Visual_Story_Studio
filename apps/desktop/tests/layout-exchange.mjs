// UI-AT-12: real Device dialog + LayoutStore + Rust codec/grants + disk artifact.
// Windows HWND admission/pickers/NTFS publication are separate acceptance items.
import assert from 'node:assert/strict'
import {join} from 'node:path'
import {fileURLToPath} from 'node:url'
import {chromium} from 'playwright'
import {createServer,normalizePath} from 'vite'
import {startService,chromiumExecutable,finishStudioCleanup} from './studio-native.mjs'
const root=fileURLToPath(new URL('../',import.meta.url)),service=startService('layout_exchange::stdio::chromium_transport')
const secret='不应进入布局文件的未保存正文 🎬。\n第二行仍在编辑。'
const project='00000001-0000-4000-8000-000000000000'
const fixture=`
 import {useRef,useState} from 'react';import {createRoot} from 'react-dom/client';import {Desk} from './Desk';import {Manuscript} from './Manuscript';import './studio.css';
 const layout={id:'${project}',axis:'x',ratio:.47,first:{id:'script',kind:'script'},second:{id:'private-chapter-00000004',kind:'preview'}};
 if(!localStorage.getItem('vss.writer.areas.v2'))localStorage.setItem('vss.writer.areas.v2',JSON.stringify({layout_schema_version:3,revision:1,layouts:{active:layout,previous:null,templates:[{name:'私人任务名称',layout,task:{projectId:'${project}',slots:[{role:'reference',target:{workId:'00000002-0000-4000-8000-000000000000',documentId:'00000003-0000-4000-8000-000000000000',chapterId:'00000004-0000-4000-8000-000000000000'}}]}}]}}));
 window.restores=[];const noop=()=>{};
 function App(){const[value,setValue]=useState(${JSON.stringify(secret)}),field=useRef(null);return <div className="studio"><Desk focus={false} blocked={false} resetKey={0} history={{handled:noop,reportVisible:noop}} taskWindows={{projectId:'${project}',capture:async()=>[],restore:async slots=>{window.restores.push(slots)}}} render={(kind,id,toolbar)=>!toolbar&&kind==='script'?<Manuscript id="synthetic" view={1} fontSize={16} value={value} field={field} onChange={setValue} onComposition={noop} onCursor={noop}/>:null}/></div>};createRoot(document.getElementById('root')).render(<App/>);
`
let browser,server,failed=false
try{
 assert.equal((await service.started).deviceOnly,true)
 const calls=[]
 server=await createServer({root,configFile:false,logLevel:'error',server:{host:'127.0.0.1',port:0,hmr:false,watch:null},plugins:[{name:'device-layout-fixture',enforce:'pre',load(id){if(id===normalizePath(join(root,'src/main.tsx')))return fixture}}]});await server.listen()
 browser=await chromium.launch({headless:true,executablePath:chromiumExecutable()});const page=await browser.newPage({viewport:{width:1280,height:800}});page.setDefaultTimeout(15000);page.setDefaultNavigationTimeout(45000)
 const errors=[];page.on('pageerror',e=>errors.push(e.message))
 await page.exposeFunction('nativeLayout',async(cmd,args)=>{calls.push({cmd,args});return service.request(cmd,args)})
 await page.addInitScript(()=>{window.__TAURI_INTERNALS__={async invoke(cmd,args={}){const r=await window.nativeLayout(cmd,args);if(r.error)throw r.error;return r.value}}})
 await page.goto('http://127.0.0.1:'+server.httpServer.address().port+'/');const body=page.getByRole('textbox',{name:'正文',exact:true});await body.waitFor();const handle=await body.elementHandle();assert.equal(await body.inputValue(),secret)
 const b=name=>page.getByRole('button',{name,exact:true}),parent=page.getByRole('dialog',{name:'布局模板',exact:true}),dialog=page.getByRole('dialog',{name:'布局安全交换',exact:true}),data=()=>page.evaluate(()=>JSON.parse(localStorage.getItem('vss.writer.areas.v2')))
 async function open(){await b('正文区域操作').click();await page.getByRole('menuitem',{name:'布局模板',exact:true}).click();await parent.waitFor()}
 await open();await parent.getByRole('button',{name:'私人任务名称',exact:true}).click();await parent.getByRole('button',{name:'安全导入导出',exact:true}).click();await dialog.waitFor();assert.equal(await dialog.getByLabel('分享名称',{exact:true}).inputValue(),'共享布局')
 await dialog.getByRole('button',{name:'预览选中布局的共享副本',exact:true}).click();await dialog.getByRole('heading',{name:'共享副本预览',exact:true}).waitFor();assert.ok((await dialog.getByLabel('布局交换预览').innerText()).includes('47.00%'))
 const exportAck=dialog.getByRole('checkbox',{name:'我已核对公开名称和布局，另存共享文件'}),publish=dialog.getByRole('button',{name:'选择文件夹并另存 JSON',exact:true});assert.equal(await publish.isDisabled(),true);await exportAck.check()
 await service.request('fixture_cancel',{});await publish.click();await publish.waitFor({state:'visible'});await page.waitForFunction(()=>!document.querySelector('[aria-label="布局安全交换"] button[disabled]')||Array.from(document.querySelectorAll('[aria-label="布局安全交换"] button')).some(b=>b.textContent==='选择文件夹并另存 JSON'&&!b.disabled))
 await service.request('fixture_fail_write',{});await publish.click();await dialog.getByRole('alert').waitFor();await publish.click();await dialog.getByText('布局副本已另存：Synthetic/shared-layout.json',{exact:true}).waitFor()
 const file=(await service.request('fixture_file',{})).value;const parsed=JSON.parse(file);assert.deepEqual(Object.keys(parsed).sort(),['layout','name','schema']);for(const value of [secret,project,'private-chapter','私人任务名称','projectId','task','chapterId'])assert.ok(!file.includes(value),value);assert.equal(parsed.layout.id,'split-1');assert.equal(parsed.layout.second.id,'pane-3')
 await exportAck.check();await publish.click();await dialog.getByText('布局副本已另存：Synthetic/shared-layout.json',{exact:true}).waitFor();assert.equal((await service.request('fixture_file',{})).value,file)
 await service.request('fixture_import',{text:file});const before=await data();await dialog.getByRole('button',{name:'原生选择并核验布局文件',exact:true}).click();await dialog.getByRole('heading',{name:'导入副本预览',exact:true}).waitFor();assert.deepEqual(await data(),before)
 const title=dialog.getByLabel('新本机模板名称',{exact:true}),importAck=dialog.getByRole('checkbox',{name:'我已核对布局，新增本机模板并保留现有配置'}),confirm=dialog.getByRole('button',{name:'确认新增本机模板',exact:true});await title.fill('私人任务名称');await importAck.check();await confirm.click();await dialog.getByText('名称已使用，请换一个。',{exact:true}).waitFor();assert.deepEqual(await data(),before)
 await title.fill('安全导入的布局');assert.equal(await confirm.isDisabled(),true);await importAck.check();await confirm.click();await dialog.getByText('已新增本机模板；当前布局和辅助窗口保留。',{exact:true}).waitFor();const saved=await data();assert.equal(saved.layouts.templates.length,before.layouts.templates.length+1);assert.deepEqual(saved.layouts.active,before.layouts.active);assert.deepEqual(Object.keys(saved.layouts.templates.at(-1)).sort(),['layout','name']);assert.deepEqual(await page.evaluate(()=>window.restores),[])
 await dialog.getByRole('button',{name:'返回布局模板',exact:true}).click();await parent.getByRole('button',{name:'应用布局',exact:true}).click();await parent.waitFor({state:'hidden'});assert.equal(await body.evaluate((el,old)=>el===old,handle),true);assert.equal(await body.inputValue(),secret);assert.deepEqual(await page.evaluate(()=>window.restores),[])
 await open();await parent.getByRole('button',{name:'安全导入导出',exact:true}).click();await dialog.waitFor();await service.request('fixture_import',{text:file});await dialog.getByRole('button',{name:'原生选择并核验布局文件',exact:true}).click();await dialog.getByRole('heading',{name:'导入副本预览',exact:true}).waitFor();await service.request('fixture_import',{text:file.replace('"kind":"script"','"kind":"script","text":"private"')});await dialog.getByRole('button',{name:'原生选择并核验布局文件',exact:true}).click();await dialog.getByRole('alert').waitFor();assert.equal(await dialog.getByLabel('布局交换预览').count(),0)
 await service.request('fixture_import',{text:file});await dialog.getByRole('button',{name:'原生选择并核验布局文件',exact:true}).click();await dialog.getByRole('heading',{name:'导入副本预览',exact:true}).waitFor();await title.fill('不能覆盖其他窗口');await importAck.check();await page.evaluate(()=>{const key='vss.writer.areas.v2',r=JSON.parse(localStorage.getItem(key));r.revision++;r.layouts.templates.push({name:'其他窗口的新增',layout:{id:'script',kind:'script'}});localStorage.setItem(key,JSON.stringify(r))});const external=await data();await confirm.click();await dialog.getByText('其他窗口已修改布局，请重新打开工作区。',{exact:true}).waitFor();assert.deepEqual(await data(),external);assert.equal(await body.inputValue(),secret);assert.equal(await body.evaluate((el,old)=>el===old,handle),true)
 assert.deepEqual(errors,[]);console.log('Passed UI-AT-12 Chromium + native device codec/grants; requests',calls.length,'bytes',Buffer.byteLength(file))
}catch(error){failed=true;throw error}finally{await finishStudioCleanup([()=>browser?.close(),()=>server?.close(),()=>service.close()],failed)}
