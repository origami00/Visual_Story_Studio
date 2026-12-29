// Spawn a one-use Rust test harness. A Chromium page can only access the synthetic
// project's fixed command list while this script owns the child process.
import { spawn } from 'node:child_process'
import { createInterface } from 'node:readline'
import { createServer, preview } from 'vite'
import { chromium } from 'playwright'
import { fileURLToPath } from 'node:url'
import { existsSync } from 'node:fs'
import assert from 'node:assert/strict'
import {desktopSchema} from './development-lineage.mjs'

const root=fileURLToPath(new URL('../',import.meta.url))
const edge='C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe'
export function chromiumExecutable() {
  return process.env.CHROMIUM_PATH || process.env.VSS_EDGE_PATH || (existsSync(edge) ? edge : undefined)
}
export function startService(testName='studio_tests::chromium_transport',startupTimeoutMs=300000,serviceTemp) {
  // Local portable validation may reuse a freshly built test executable. The
  // Windows candidate keeps the normal locked Cargo path by default.
  const runner=process.env.VSS_SERVICE_RUNNER
  // Only Cargo consumes the separator. Passing it to libtest directly turns
  // --ignored into a filter and silently skips the transport test.
  const harness=['--ignored','--nocapture','--exact',testName]
  const args=runner?harness:['test','--locked','--manifest-path','src-tauri/Cargo.toml','--',...harness]
  // Restrict a disk observer to a fresh test directory. Never expose this
  // path through the browser protocol or change the browser's own temp root.
  const env=serviceTemp ? {...process.env,TMPDIR:serviceTemp,TMP:serviceTemp,TEMP:serviceTemp} : process.env
  const child=spawn(runner||'cargo',args,{cwd:root,env,stdio:['pipe','pipe','inherit']})
  const requests=new Map()
  let next=1
  let ready
  const started=new Promise((resolve,reject)=>{
    ready=resolve
    const timer=setTimeout(()=>{reject(new Error('Rust fixture did not start within '+startupTimeoutMs+'ms'));child.kill()},startupTimeoutMs)
    timer.unref()
    child.once('error',error=>{clearTimeout(timer);reject(error)})
    child.once('close',()=>{clearTimeout(timer);reject(new Error('Rust fixture closed before starting'))})
    ready=msg=>{clearTimeout(timer);resolve(msg)}
  })
  const ended=new Promise(resolve=>child.once('close',code=>{
    for(const {reject} of requests.values()) reject(new Error('Test service terminated'))
    requests.clear()
    resolve(code)
  }))
  const lines=createInterface({input:child.stdout})
  lines.on('line',line=>{
    const start=line.indexOf('VSS_TEST ')
    if(start<0) return
    const data=JSON.parse(line.slice(start+9))
    if(data.ready) {ready(data);return}
    const pending=requests.get(data.id)
    if(!pending)return
    requests.delete(data.id)
    pending.resolve(data)
  })
  function request(command,args) {
    return new Promise((resolve,reject)=>{
      const id=next++
      requests.set(id,{resolve,reject})
      child.stdin.write(JSON.stringify({id,command,args})+'\n')
    })
  }
  return {started,request,async close(){child.stdin.end();assert.equal(await ended,0,'Rust fixture integrity check')}}
}

// Always finish each owned resource. A secondary shutdown failure must not
// replace the startup/UI assertion that explains why the run failed.
export async function finishStudioCleanup(cleanups,failed) {
  let firstError
  for(const close of cleanups) {
    try {await close()} catch(error) {firstError??=error}
  }
  if(!failed&&firstError)throw firstError
}

// Tauri's window events use only a local callback table. Application commands go
// over the pipe to the same modules used by the Windows host.
function install() {
  const handlers=new Map()
  let next=1, close
  window.synthetic={calls:[],close:()=>handlers.get(close)?.({}),closed:false}
  window.__TAURI_INTERNALS__={
    transformCallback(callback){const key=next++;handlers.set(key,callback);return key},
    unregisterCallback(key){handlers.delete(key)},
    async invoke(command,args={}){
      window.synthetic.calls.push(command)
      if(command==='plugin:event|listen') {
        if(args.event==='vss:close-requested') close=args.handler
        return args.handler
      }
      if(command==='mark_editor_ready')return
      if(command==='confirm_close'){window.synthetic.closed=true;return}
      const result=await window.testCommand(command,args)
      if(result.error)throw result.error
      return result.value
    }
  }
}

export async function runStudio(test,{testName,timeoutMs=8000,startupTimeoutMs=300000,...options}={}) {
  const built = process.env.VSS_STUDIO_DIST === '1'
  if (built) assert.ok(existsSync(root + 'dist/index.html'), 'VSS_STUDIO_DIST=1 requires pnpm build in this checkout')
  const service=startService(testName,startupTimeoutMs,options.serviceTemp)
  let browser,server,report,failed=false
  try {
    const ready=await service.started
    const {schema}=ready
    // Fail before the first UI action if a shared Cargo target supplied a
    // runner from a different checkout.
    assert.equal(schema,desktopSchema,'The Rust fixture must use this checkout’s Development schema')
    const errors=[]
    const commands=[]
    const samples=[]
    // Exercise the packaged chunks without exposing a project or starting a
    // Windows process. Never silently fall back to source in built mode.
    const base = { root, configFile: false, envDir: false, logLevel: 'error' }
    const local = { host: '127.0.0.1', port: 0, cors: false, open: false }
    if (built) {
      server = await preview({ ...base, build: { outDir: 'dist' }, preview: local })
    } else {
      server = await createServer({ ...base, server: { ...local, hmr: false, watch: null } })
      await server.listen()
    }
    const url='http://127.0.0.1:'+server.httpServer.address().port+'/'
    browser=await chromium.launch({headless:true,executablePath:chromiumExecutable()})
    const page=await browser.newPage({viewport:{width:1216,height:764}})
    page.setDefaultTimeout(timeoutMs)
    // Vite compiles lazy imports on the first navigation of a cold CI worker.
    page.setDefaultNavigationTimeout(Math.max(45000,timeoutMs))
    page.on('pageerror',err=>errors.push(err.message))
    await page.route('**/*',route=>route.request().url().startsWith(url)?route.continue():route.abort())
    await page.exposeFunction('testCommand',async(command,args)=>{
      commands.push(command)
      const start=performance.now()
      if(command==='choose_manuscript_source' && options.manuscriptUtf8!==undefined) {
        // This argument lives only on the Rust test pipe. The client still
        // submits the active project ID alone and never supplies a file path.
        assert.deepEqual(Object.keys(args),['projectId'])
        args={...args,testManuscriptUtf8:options.manuscriptUtf8}
      }
      const data=await service.request(command,args)
      if(data.nativeMs!==undefined)samples.push({command,nativeMs:data.nativeMs,pipeMs:performance.now()-start})
      if(data.error&&!options.expectedError?.(command,data.error)) errors.push(command+' '+data.error)
      await options.afterReply?.(command,data)
      return data
    })
    await page.addInitScript(install)
    const open=async()=>{
      await page.goto(url)
      await page.locator('button.recent').filter({hasText:'合成事件项目'}).click()
      await page.locator('textarea.prose').waitFor()
    }
    try {
      const start=performance.now()
      await open()
      await test({page,open,commands,schema,ready,request:service.request,samples,openMs:performance.now()-start})
      assert.deepEqual(errors,[])
    } catch(error) {
      console.error({errors,commands,screen:(await page.locator('body').innerText().catch(()=>'(closed)')).slice(0,2000)})
      throw error
    }
    report={schema,requests:commands.length}
  } catch(error) {
    failed=true
    throw error
  } finally {
    await finishStudioCleanup([()=>browser?.close(),()=>server?.close(),()=>service.close()],failed)
  }
  // The child verifies the closed SQLite file at EOF. Report success only
  // after those assertions complete and its exit code has been checked.
  console.log('Passed synthetic Chromium + Rust/SQLite, schema',report.schema,report.requests,'requests',built ? '(dist)' : '(source)')
}
