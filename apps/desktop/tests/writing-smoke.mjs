import { desktopSchema } from './development-lineage.mjs'
// Exercise the actual Windows build with its own isolated WebView2 and real
// folder picker. Never pass an existing project directory to this test.
import { chromium } from 'playwright'
import { spawn } from 'node:child_process'
import { createServer } from 'node:net'
import { once } from 'node:events'
import { access, lstat, mkdir, readFile, realpath, writeFile, readdir } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'
import { tmpdir } from 'node:os'
import { randomUUID, createHash } from 'node:crypto'
import { basename, isAbsolute, join, relative, resolve, sep } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import assert from 'node:assert/strict'

const exe = resolve(process.argv[2] || 'src-tauri/target/x86_64-pc-windows-msvc/debug/vss-desktop-dev.exe')
assert.equal(basename(exe), 'vss-desktop-dev.exe')
assert.equal(process.platform, 'win32')
await access(exe)
const helper = fileURLToPath(new URL('./native-dialog.ps1', import.meta.url))
const exercise = randomUUID()
const mode = (process.argv[4] || '--core').replace(/^--/, '')
const controllerMode = mode === 'webview'
const webviewMode = controllerMode || mode === 'webview-cdp'
const exportMode = ['export','export-scale','export-pdf'].includes(mode)
assert.ok(exportMode || webviewMode || ['backup','upgrade-work','core','editing','editorial','manuscript-picker','chapters','chapter-failure','chapter-legacy','chapter-layout',
  'history','history-structure','history-recovery','history-performance','history-guards','workspace-windows','cli-inspect',
  'cli-batch-edit','cli-chapter-structure'].includes(mode),'Unknown mode')
const root = resolve(process.argv[3] || tmpdir(), 'vss-writing-' + exercise)
const location = join(root,'中文测试 01')
const existing = join(root,'已有内容')
const exportsDir = join(root,'副本')
await mkdir(root)
for(const folder of [location, existing, exportsDir]) await mkdir(folder)
await writeFile(join(existing,'unrelated.txt'),'must remain unchanged',{flag:'wx'})
const receipts = []
const errors = []
const evidence = {exercise, mode, exeSha256:createHash('sha256').update(await readFile(exe)).digest('hex'),receipts, errors, exits:[], reads:[]}
console.log('Evidence:',root)
let app, browser, page, hold, launchedAt, verifiedChild
const crashes = []
evidence.crashes = crashes
evidence.launches = []
const button = name => page.getByRole('button', {name, exact:true})
const input = name => page.getByRole('textbox', {name,exact:true})
const draft = () => input('正文')
const snap = async name => {
  await page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done))))
  await page.screenshot({path:join(root, name + '.png')})
}
async function persist() { await writeFile(join(root,'results.json'),JSON.stringify(evidence,null,2)) }
async function pass(label) {
  console.log('PASS',label)
  receipts.push({label,at:new Date().toISOString(),pid:app.pid})
  await persist()
}
async function until(get, limit, label) {
  const end=Date.now()+limit
  let failure
  do {
    try {const x=await get();if (x) return x} catch(e) { failure=e }
    if (app && (app.exitCode!==null || app.signalCode!==null)) throw Error('Application exited during ' + label + ' (' + app.exitCode + ')')
    if (evidence.startError) throw Error('Windows process could not start (' + evidence.startError + ')')
    await delay(240)
  } while (Date.now()<end)
  throw Error('Timeout waiting for ' + label + (failure?' '+failure.message+' '+(failure.cause?.code??''):''))
}
async function launch(program=exe) {
  assert.ok(!app || app.exitCode!==null || app.signalCode!==null,'The previous exercise must exit first')
  verifiedChild=undefined
  assert.equal(basename(program),'vss-desktop-dev.exe')
  if (program!==exe) evidence.legacySha256=createHash('sha256').update(await readFile(program)).digest('hex')
  const env={...process.env}
  let port,base
  if (!controllerMode) {
    const server=createServer()
    server.listen(0,'127.0.0.1')
    await once(server,'listening')
    port=server.address().port
    await new Promise(done=>server.close(done))
    base='http://127.0.0.1:'+port
    env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-address=127.0.0.1 --remote-debugging-port='+port
    env.WEBVIEW2_USER_DATA_FOLDER=join(root,'isolated-webview')
  }
  launchedAt=Date.now()
  if (controllerMode) {
    // Use the exact running WebView2 controller and its private exercise
    // profile. No open debugger, no path, code or project provided by CI.
    for (const key of Object.keys(env)) {
      if (/^WEBVIEW2_(?:ADDITIONAL_BROWSER_ARGUMENTS|USER_DATA_FOLDER|PIPE_FOR_SCRIPT_DEBUGGER)$/i.test(key)) delete env[key]
    }
    env.VSS_CATALOG_EXERCISE=exercise
  }
  app=spawn(program,['--exercise='+exercise],{env,stdio:['ignore','ignore','pipe'],cwd:root})
  // Exercise diagnostics are fixed markers, never raw stderr or command lines.
  let marker='', controllerPid, controllerResult, controllerFailed=false
  app.stderr.setEncoding('utf8')
  app.stderr.on('data',chunk=>{
    const lines=(marker+chunk).split('\n')
    marker=lines.pop().slice(-128)
    for(const line of lines){
      const value=line.trim()
      if (controllerMode) {
        const pid=/^VSS_EXERCISE webview-pid (\d+)$/u.exec(value)
        const summary=/^VSS_EXERCISE result (\d+) (\d+) ([0-9.]+) ((?:Edg|Chrome)\/[0-9.]+) (\d+) (\d+) (\d+)$/u.exec(value)
        if (pid) controllerPid=Number(pid[1])
        if (summary) controllerResult=summary
        if (/^VSS_EXERCISE (?:probe-failed|startup-failed|runtime-unavailable)$/u.test(value)) controllerFailed=true
        if (pid || summary || /^VSS_EXERCISE (?:probe-failed|catalog [a-z]+)$/u.test(value)) console.log(value)
      }
      if(/^VSS_EXERCISE (?:builder|isolated-profile|window-build|window-built|startup-failed|runtime-unavailable|runtime [0-9.]{1,48})$/u.test(value)){
        console.log(value)
        ;(evidence.startup??=[]).push(value)
      }
    }
  })
  const child=app
  child.once('error',error=>{evidence.startError=error.code??'SPAWN_FAILED'})
  child.once('exit',(code,signal)=>evidence.exits.push({pid:child.pid,code,signal,at:new Date().toISOString()}))
  console.log('Launched own process',app.pid)
  if (controllerMode) {
    await until(()=>{
      if (controllerFailed) return true
      return controllerPid && controllerResult
    },150000,'the controller catalog proof')
    assert.equal(controllerFailed,false,'Embedded WebView2 exercise failed')
    const [,w,h,dpi,agent,recents,registered,invalid]=controllerResult
    const webview={width:Number(w),height:Number(h),scale:Number(dpi),agent}
    assert.ok(webview.width>0 && webview.height>0 && webview.scale>0)
    assert.ok(controllerPid>0 && controllerPid!==child.pid)
    const response=await nativeControl('identify',undefined,undefined,false,['-WebviewProcess',String(controllerPid)]).completed
    const native=/^FIXTURE (\d+) (\d+) (\d+) (\d+)\s*$/mu.exec(response)
    const endpoint=/^WEBVIEW (\d+) 0 exercise-profile\s*$/mu.exec(response)
    assert.ok(native && endpoint && child.exitCode===null,'Missing HWND or native browser identity proof')
    assert.equal(Number(native[1]),child.pid)
    assert.ok(Number(native[2])>0 && Number(native[3])>0)
    assert.equal(Number(endpoint[1]),controllerPid)
    evidence.ipc={listProjects:Number(recents),registeredProjects:Number(registered),invalidRegistrations:Number(invalid)}
    assert.deepEqual(evidence.ipc,{listProjects:0,registeredProjects:0,invalidRegistrations:0})
    evidence.webview=webview
    evidence.launches.push({pid:child.pid,exe:program,readyMs:Date.now()-launchedAt,sha256:evidence.exeSha256,
      webview,hwnd:native[2],dpi:Number(native[3]),startTicks:native[4],parent:process.pid,
      webviewPid:controllerPid,debugPort:0,userDataRoot:'exercise-profile',bindingsEmpty:true,transport:'webview2-controller'})
    evidence.projectCenter=true
    await pass('Controller PID, HWND, isolated WebView2 profile, empty catalogs and Project Center interaction verified')
    return
  }
  const conn = await until(async()=>{
    const r=await fetch(base+'/json/version',{signal:AbortSignal.timeout(1500),redirect:'error'})
    if(!r.ok) return
    const info=await r.json()
    return info.webSocketDebuggerUrl
  }, 240000,'the local test WebView2')
  let webviewProof
  if (webviewMode) {
    const debuggerUrl=new URL(conn)
    assert.equal(debuggerUrl.protocol,'ws:')
    assert.equal(debuggerUrl.hostname,'127.0.0.1')
    assert.equal(debuggerUrl.port,String(port))
    assert.match(debuggerUrl.pathname,/^\/devtools\/browser\/[0-9a-f-]+$/u)
    assert.equal(debuggerUrl.username+debuggerUrl.password+debuggerUrl.search+debuggerUrl.hash,'')
    const response=await nativeControl('identify',undefined,undefined,false,['-DebugPort',String(port)]).completed
    const native=/^FIXTURE (\d+) (\d+) (\d+) (\d+)\s*$/mu.exec(response)
    const endpoint=/^WEBVIEW (\d+) (\d+) (test-root|exercise-profile)\s*$/mu.exec(response)
    assert.ok(native && endpoint && child.exitCode===null,'Missing native Window or WebView2 ownership evidence')
    assert.equal(Number(native[1]),child.pid)
    assert.ok(Number(native[2])>0 && Number(native[3])>0)
    assert.equal(Number(endpoint[2]),port)
    assert.ok(Number(endpoint[1])>0 && Number(endpoint[1])!==child.pid)
    webviewProof={hwnd:native[2],dpi:Number(native[3]),startTicks:native[4],parent:process.pid,
      webviewPid:Number(endpoint[1]),debugPort:port,userDataRoot:endpoint[3],bindingsEmpty:true}
  }
  browser=await chromium.connectOverCDP(conn,{timeout:60000})
  page=await until(()=>browser.contexts().flatMap(cx=>cx.pages()).find(p=>/^https?:\/\/tauri\.localhost(?:\/|$)/.test(p.url())),60000,'vss')
  page.on('pageerror', e=>errors.push(e.message))
  page.setDefaultTimeout(35000)
  await page.getByRole('button',{name:/^新建项目/}).first().waitFor({state:'visible'})
  await page.waitForFunction(()=>!document.querySelector('.launch')?.disabled)
  await page.evaluate(()=>Promise.all([...document.images].map(img=>img.decode())))
  evidence.webview=await page.evaluate(()=>({width:innerWidth,height:innerHeight,scale:devicePixelRatio,agent:navigator.userAgent}))
  const launchRecord={pid:child.pid,exe:program,readyMs:Date.now()-launchedAt,
    sha256:program===exe?evidence.exeSha256:evidence.legacySha256,webview:evidence.webview}
  if (webviewProof) Object.assign(launchRecord,webviewProof)
  evidence.launches.push(launchRecord)
  if (mode==='history-recovery'||mode==='backup'||mode==='upgrade-work'||mode==='editorial'||mode==='manuscript-picker'||exportMode) {
    if (mode!=='upgrade-work') assert.equal(program,exe)
    const identity=await nativeControl('identify').completed
    const info=/FIXTURE (\d+) (\d+) (\d+) (\d+)/.exec(identity)
    assert.ok(info && Number(info[1])===child.pid && Number(info[2])>0 && child.exitCode===null)
    Object.assign(launchRecord,{hwnd:info[2],dpi:Number(info[3]),startTicks:info[4],parent:process.pid})
    if (mode==='history-recovery') verifiedChild=child
  }
  console.log('Native window ready',Date.now()-launchedAt,'ms')
}
function nativeControl(action, title, folder, arm=false, extra=[]) {
  const args=['-NoProfile','-NonInteractive','-File',helper,'-AppPid',String(app.pid),'-Exercise',exercise,'-Action',action,'-TimeoutSeconds','45']
  if (folder) args.push('-Folder',folder)
  if (title) args.push('-Title',title)
  if (arm) args.push('-AwaitInput')
  args.push(...extra)
  const child=spawn('powershell.exe',args,{windowsHide:true,env:{...process.env,VSS_NATIVE_TEST_ROOT:root,
    VSS_TEST_EXE:app.spawnfile,VSS_TEST_PARENT:String(process.pid)},timeout:150000})
  let out=''
  child.stdout.on('data',d=>{out+=d})
  child.stderr.on('data',d=>{out+=d})
  const completed=once(child,'close').then(([code])=>{
    if (code!==0) throw Error('Dialog '+action+' '+code+' '+out)
    console.log(out.trim())
    return out.trim()
  })
  return { completed, async arm(){
    await Promise.race([until(()=>out.includes('ARMED'),120000,'armed native close'),completed])
    return ()=>{ child.stdin.end('close\n'); return completed }
  }}
}
async function folderDialog(control,title,folder) {
  const click=control.click({timeout:120000})
  const task=nativeControl(folder?'folder':'cancel',title,folder)
  await Promise.all([task.completed,click])
}
async function exited() {
  if (app.exitCode===null) await Promise.race([
    once(app,'exit'), delay(90000,undefined,{ref:false}).then(()=>{throw Error('VSS did not exit cleanly')})
  ])
  assert.equal(app.exitCode,0)
  await browser?.close().catch(()=>{})
  page=null
}
// Never look up and kill a process by name or PID. The original child handle
// must still be live, and must match the one validated by the native helper.
function ownedChild(child) {
  assert.ok(child && child===app && child.exitCode===null && child.signalCode===null && !child.killed)
  assert.deepEqual(child.spawnargs,[child.spawnfile,'--exercise='+exercise])
  assert.equal(basename(root),'vss-writing-'+exercise)
  assert.equal(basename(child.spawnfile),'vss-desktop-dev.exe')
}
async function crashFixture() {
  assert.equal(mode,'history-recovery')
  const child=verifiedChild
  ownedChild(child)
  assert.equal(child.spawnfile,exe)
  assert.equal(child.pid,evidence.launches.at(-1).pid)
  await verifyFixture()
  ownedChild(child)
  const done=once(child,'exit')
  assert.ok(child.kill('SIGKILL'))
  const [code,signal]=await Promise.race([done,delay(15000,undefined,{ref:false}).then(()=>{throw Error('Exercise did not terminate')})])
  assert.ok(signal==='SIGKILL' || (code!==null && code!==0))
  crashes.push({pid:child.pid,code,signal,at:new Date().toISOString(),launch:evidence.launches.length})
  verifiedChild=undefined
  await browser?.close().catch(()=>{})
  page=null
  await persist()
}
const database=join(location,'data','project.sqlite3')
const identities=new Map()
async function verifyFixture() {
  // Keep a stable identity across launches and never operate on redirected files.
  assert.equal(basename(root),'vss-writing-'+exercise)
  for (const path of [root,location,join(location,'data'),database]) {
    const info=await lstat(path,{bigint:true})
    assert.ok(!info.isSymbolicLink())
    assert.equal((await realpath(path)).toLowerCase(),path.toLowerCase())
    if (path===database) assert.ok(info.isFile() && info.nlink===1n)
    else assert.ok(info.isDirectory())
    const id=String(info.dev)+'/'+info.ino
    if (!identities.has(path)) identities.set(path,id)
    assert.equal(identities.get(path),id,'exercise path identity changed')
  }
}
async function inspectDatabase(lines, path=database) {
  await verifyFixture()
  if (path!==database) {
    const child=relative(root,path)
    assert.ok(child && child!=='..' && !child.startsWith('..'+sep) && !isAbsolute(child))
    const stat=await lstat(path)
    assert.ok(stat.isFile() && stat.nlink===1)
    assert.equal((await realpath(path)).toLowerCase(),path.toLowerCase())
  }
  const inspect=spawn('python',['-I','-B','-c',lines.join('\n'),path],{windowsHide:true,timeout:30000})
  let value=''
  inspect.stdout.on('data',d=>{value+=d})
  inspect.stderr.on('data',d=>{value+=d})
  const [code]=await once(inspect,'close')
  assert.equal(code,0,value)
  return value.trim()
}
async function databaseCheck(expected) {
  const value=await inspectDatabase([
    'import sqlite3,sys,json,pathlib,hashlib',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True,timeout=5)",
    'assert db.execute("PRAGMA application_id").fetchone()[0]==0x56535344',
    `assert db.execute("PRAGMA user_version").fetchone()[0]==${desktopSchema}`,
    'assert db.execute("PRAGMA integrity_check").fetchone()==("ok",)',
    'assert not db.execute("PRAGMA foreign_key_check").fetchall()',
    'rows=db.execute("SELECT content_json,revision FROM content_blocks WHERE deleted_at IS NULL").fetchall()',
    'assert len(rows)==1',
    'print(hashlib.sha256(json.loads(rows[0][0])["text"].encode()).hexdigest(),rows[0][1],db.execute("SELECT count(*) FROM command_receipts").fetchone()[0])',
    'db.close()',
  ])
  const [sha256,revision,commands]=value.split(' ')
  assert.equal(sha256,createHash('sha256').update(expected).digest('hex'))
  evidence.reads.push({at:new Date().toISOString(),pid:app.pid,bytes:Buffer.byteLength(expected),sha256,revision,commands})
  return value
}
async function denyWrites(exclusive=false) {
  await verifyFixture()
  hold=spawn('python',['-I','-B','-c',[
    'import sqlite3,sys,pathlib',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=rw',uri=True,timeout=5)",
    exclusive ? "db.execute('BEGIN EXCLUSIVE')" : "db.execute('BEGIN IMMEDIATE')",
    "print('LOCKED',flush=True)",
    'sys.stdin.readline()',
    'db.rollback()',
    'db.close()',
  ].join('\n'),database],{windowsHide:true,timeout:210000})
  let output=''
  hold.stdout.on('data',d=>{output+=d})
  await until(()=>output.includes('LOCKED'),60000,'isolated test write contention')
}
async function release() {
  if (!hold || hold.exitCode!==null) return
  const ended=once(hold,'exit')
  hold.stdin.end('\n')
  await ended
  hold=undefined
}

async function editingChecks() {
  await launch()
  await page.keyboard.press('Control+n')
  await folderDialog(button('选择空文件夹'),'选择空项目文件夹',location)
  await input('项目名称').fill('写作专项')
  await button('创建项目').click()
  await input('作品名称').fill('第一部')
  await button('创建作品').click()
  await draft().waitFor()
  await draft().focus()
  const base = '潮声里，'
  await page.keyboard.insertText(base)
  await page.locator('.save-state.clean').waitFor()
  const session=await page.context().newCDPSession(page)
  // Drive Chromium's composition path inside WebView2. This is not a physical IME test.
  await session.send('Input.imeSetComposition',{text:'chuan',selectionStart:5,selectionEnd:5})
  assert.equal(await draft().inputValue(),base+'chuan')
  await nativeControl('close').completed
  await page.getByRole('alert').filter({hasText:'输入法'}).waitFor()
  await databaseCheck(base)
  await session.send('Input.insertText',{text:'船'})
  await session.detach()
  const one=base+'船'
  assert.equal(await draft().inputValue(),one)
  await page.locator('.save-state.clean').waitFor()
  assert.equal(await page.getByRole('alert').filter({hasText:'输入法'}).count(),0)
  const prior=await databaseCheck(one)
  await pass('WebView2 composition blocks exit and partial saves until a Chinese character commits once')

  await denyWrites(true)
  await draft().fill('')
  await page.keyboard.press('Control+s')
  await page.locator('.save-state.error').waitFor()
  await draft().fill(one)
  await release()
  await page.keyboard.press('Control+s')
  await page.locator('.save-state.clean').waitFor()
  assert.equal(await databaseCheck(one),prior)

  // A row update error follows a different path from SQLITE_BUSY. An undo
  // after the error must not write a transient deletion, even for one revision.
  const changeFixture = async statement => inspectDatabase([
    'import sqlite3,sys,pathlib',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=rw',uri=True,timeout=5)",
    'assert db.execute("PRAGMA application_id").fetchone()[0]==0x56535344',
    'assert db.execute("SELECT count(*) FROM works").fetchone()[0]==1',
    'db.execute('+JSON.stringify(statement)+')',
    'db.close()',
  ])
  await changeFixture("CREATE TRIGGER exercise_deny_body BEFORE UPDATE OF content_json ON content_blocks BEGIN SELECT RAISE(ABORT, 'exercise'); END")
  await draft().fill('')
  await page.keyboard.press('Control+s')
  await page.locator('.save-state.error').waitFor()
  await changeFixture('DROP TRIGGER exercise_deny_body')
  await draft().fill(one)
  await page.keyboard.press('Control+s')
  await page.locator('.save-state.clean').waitFor()
  assert.equal(await databaseCheck(one),prior)
  await pass('Undo after exclusive locking and an aborted update preserves the exact body, revision and receipt count')

  await page.locator('[data-kind=tree] .desk-label').click()
  await page.getByRole('menuitem',{name:'最大化区域',exact:true}).click()
  await draft().waitFor({state:'hidden'})
  await page.keyboard.press('Control+n')
  await input('作品名称').fill('第二部')
  await button('创建作品').click()
  await draft().waitFor()
  await page.waitForFunction(()=>document.activeElement?.getAttribute('aria-label')==='正文')
  const longText='段落与换行  𠮷 e\u0301 👩‍💻\n\n'.repeat(3000)+'最后一行。'
  const started = Date.now()
  // CDP insertText into a Windows textarea can spend tens of seconds laying out
  // thousands of hard line breaks. Keep the fixture and record that cost.
  await draft().fill(longText,{timeout:120000})
  evidence.longInputMs=Date.now()-started
  const suffix='再写一句。'
  const two=longText+suffix
  const nextInput=Date.now()
  await page.keyboard.insertText(suffix)
  assert.ok(await draft().inputValue()===two)
  evidence.nextInputAndReadMs=Date.now()-nextInput
  console.log('WebView2 long text insertion',evidence.longInputMs,'ms, next input and read',evidence.nextInputAndReadMs,'ms')
  async function selectWork(title,text) {
    const tab=page.getByRole('tab',{name:'作品',exact:true})
    if (await tab.getAttribute('aria-selected')!=='true') await tab.click()
    await page.locator('.work-row').filter({hasText:title}).click()
    await page.waitForFunction(value=>{
      const area=document.querySelector('textarea.prose[data-document]')
      return area?.value===value && !area.readOnly && document.activeElement===area
    },text)
    assert.equal(await draft().inputValue(),text)
  }
  // Inspect the focused editor before any work-row click or test-driven focus
  // can mask an incorrect initial work or insertion point.
  async function checkCaret(text,offset,previous='') {
    await page.waitForFunction(({text,offset})=>{
      const area=document.activeElement
      return area instanceof HTMLTextAreaElement && area.matches('textarea.prose[data-document]') &&
        !area.readOnly && area.value===text && area.selectionStart===offset && area.selectionEnd===offset
    },{text,offset})
    if (!previous) return
    // A nonzero scrollTop alone also passes when a jump leaves the target
    // thousands of lines offscreen. Measure the preceding glyph after layout.
    const visible=await draft().evaluate(async (area,{offset,previous})=>{
      await new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))
      if (document.activeElement!==area || area.selectionStart!==offset || area.selectionEnd!==offset ||
          area.scrollTop<=0 || area.value.slice(offset-previous.length,offset)!==previous) return false
      const mirror=area.parentElement.querySelector('.prose.mirror').cloneNode(false)
      mirror.style.width=area.clientWidth+'px'
      mirror.textContent=area.value
      area.after(mirror)
      try {
        const range=document.createRange()
        range.setStart(mirror.firstChild,offset-previous.length)
        range.setEnd(mirror.firstChild,offset)
        const box=range.getBoundingClientRect()
        const top=box.top-mirror.getBoundingClientRect().top-area.scrollTop
        return box.height>0 && top>=-1 && top+box.height<=area.clientHeight+1
      } finally { mirror.remove() }
    },{offset,previous})
    assert.ok(visible,'Expected the saved or requested character inside the visible editor')
  }
  await selectWork('第一部',one)
  await page.keyboard.press('Control+End')
  await page.keyboard.insertText('靠岸了。')
  const continued=one+'靠岸了。'
  await page.keyboard.press('Control+w')
  await page.getByRole('button',{name:/^打开项目/}).waitFor()
  await page.locator('button.recent').filter({hasText:'写作专项'}).click()
  await checkCaret(continued,continued.length)
  await pass('An immediate close saves the final sentence and resumes its collapsed caret')

  // The newest edit belongs to the first work, which is also the fallback
  // when no preference exists. Leave from the other work without editing it.
  await selectWork('第二部',two)
  const middle=two.indexOf('𠮷',Math.floor(two.length/2))+'𠮷'.length
  assert.ok(middle>two.length/2 && middle<two.length)
  await draft().evaluate((area,offset)=>{
    area.setSelectionRange(offset,offset)
    area.scrollTop=(area.scrollHeight-area.clientHeight)/2
  },middle)
  await checkCaret(two,middle,'𠮷')
  await page.keyboard.press('Control+w')
  await page.getByRole('button',{name:/^打开项目/}).waitFor()
  await nativeControl('close').completed
  await exited()
  await launch()
  await openProject()
  await checkCaret(two,middle,'𠮷')
  const options=page.getByLabel('当前作品',{exact:true}).locator('option')
  assert.deepEqual(await options.allTextContents(),['第一部','第二部'])
  assert.equal(await options.and(page.locator(':checked')).textContent(),'第二部')
  await pass('Picker reopen resumes the non-default work with its collapsed caret inside the long draft')
  await selectWork('第一部',continued)
  await selectWork('第二部',two)
  await page.keyboard.press('Control+g')
  await input('行号或行列').fill('５９９９：９')
  await input('行号或行列').press('Enter')
  await checkCaret(two,two.lastIndexOf('𠮷')+'𠮷'.length,'𠮷')
  assert.equal(await draft().inputValue(), two)
  await pass('WebView2 shows the caret after the final 𠮷 by Unicode column without changing the long draft')
  evidence.longDraftBytes=Buffer.byteLength(two)
  await pass('Switching works, restoring the editor, and reopening keep two independent drafts intact')
  await nativeControl('close').completed
  await exited()

  // Corrupt only the fresh exercise database after the test process has exited.
  // A failed open must keep its bytes exactly as they were and never offer an empty editor.
  await inspectDatabase([
    'import sqlite3,sys,pathlib',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=rw',uri=True)",
    'assert db.execute("PRAGMA application_id").fetchone()[0]==0x56535344',
    'assert db.execute("SELECT count(*) FROM works").fetchone()[0]==2',
    'changed=db.execute("UPDATE content_blocks SET content_json=? WHERE id=(SELECT min(id) FROM content_blocks)",(\'{"text":null}\',)).rowcount',
    'if changed!=1: raise ValueError("expected one fixture row")',
    'db.commit()',
    'db.close()',
  ])
  const before=await readFile(database)
  await launch()
  await page.getByRole('button',{name:/^写作专项/}).first().click()
  await page.getByRole('alert').filter({hasText:'无法完整读取'}).waitFor()
  assert.equal(await draft().count(),0)
  await snap('06-read-failed')
  await nativeControl('close').completed
  await exited()
  assert.ok(before.equals(await readFile(database)), 'failed open changed the exercise database')
  await pass('Unreadable content keeps the editor closed and the exercise SQLite file byte-identical')
}

async function coreChecks() {
  await launch()
  await snap('01-library')
  await page.getByRole('button',{name:/^新建项目/}).click()
  await folderDialog(button('选择空文件夹'),'选择空项目文件夹',location)
  await page.getByText(location,{exact:true}).waitFor()
  await folderDialog(button('选择空文件夹'),'选择空项目文件夹')
  await page.getByText(/当前未选择位置/).waitFor()
  assert.equal(await button('创建项目').isDisabled(),true)
  assert.deepEqual(await readdir(location),[])
  await folderDialog(button('选择空文件夹'),'选择空项目文件夹',location)
  await page.getByText(location,{exact:true}).waitFor()
  await folderDialog(button('选择空文件夹'),'选择空项目文件夹',existing)
  await page.getByRole('alert').waitFor()
  assert.equal(await button('创建项目').isDisabled(),true)
  assert.deepEqual(await readdir(location),[])
  assert.deepEqual(await readdir(existing),['unrelated.txt'])
  assert.equal(await readFile(join(existing,'unrelated.txt'),'utf8'),'must remain unchanged')
  await pass('Cancelling folder choice and rejecting a non-empty target leave existing data alone')
  await folderDialog(button('选择空文件夹'),'选择空项目文件夹',location)
  await page.getByText(location,{exact:true}).waitFor()
  await input('项目名称').fill('渡口来信')
  await snap('02-chosen')
  await button('创建项目').click()
  await input('作品名称').fill('潮水退去以前')
  await button('创建作品').click()
  await draft().waitFor()
  assert.equal(await draft().inputValue(),'')
  await page.waitForFunction(()=>document.activeElement?.getAttribute('aria-label')==='正文')
  await access(database)
  await pass(`Chosen native NTFS folder contains a new schema-${desktopSchema} project and independent work`)
  const a='　天还没亮，渡口就已经亮了灯。\n\n沈禾听见有人在敲码头边的铁栏杆。她循声走去，第三根栏杆上，系着一只鼓鼓囊囊的蓝布袋。\n\n“还有最后一班船吗？”\n\n“有。船长在等你的信。”\n\n🪶　'
  await draft().fill(a)
  await page.locator('.save-state.clean').waitFor()
  assert.equal(await draft().inputValue(),a)
  await databaseCheck(a)
  await snap('03-writing')
  await pass('Idle automatic save preserves spaces, Unicode, punctuation and newlines on disk')
  const finish=nativeControl('close',undefined,undefined,true)
  const signal=await finish.arm()
  const last='\n她提起布袋，船笛恰好响了。'
  await draft().focus()
  await page.keyboard.press('Control+End')
  await page.keyboard.insertText(last)
  const lastInput=Date.now()
  evidence.beforeClose=await page.locator('.save-state').getAttribute('class')
  await signal()
  await exited()
  evidence.inputToExitCheckMs=Date.now()-lastInput
  console.log('State before close:',evidence.beforeClose,'Input to exit check',evidence.inputToExitCheckMs,'ms')
  assert.match(evidence.beforeClose,/\b(dirty|saving)\b/)
  await databaseCheck(a+last)
  await pass('Native WM_CLOSE posted immediately after typing saved the unflushed last sentence')
  await launch()
  await folderDialog(page.getByRole('button',{name:/^打开项目/}),'打开 vss 项目文件夹',location)
  await draft().waitFor()
  assert.equal(await draft().inputValue(),a+last)
  await pass('Second process reopens the original folder from disk')
  const extra='\n\n那封信，是写给十年后的她的。'
  const latest=a+last+extra
  await denyWrites()
  await draft().focus()
  await page.keyboard.press('Control+End')
  await page.keyboard.insertText(extra)
  await page.keyboard.press('Control+s')
  await page.locator('.save-state.error').waitFor()
  assert.equal(await draft().inputValue(),latest)
  await databaseCheck(a+last)
  await page.keyboard.press('Control+n')
  await input('作品名称').fill('第二部的名字')
  await button('创建作品').click()
  await page.getByRole('dialog',{name:'新建作品'}).getByRole('alert').filter({hasText:'保留在窗口'}).waitFor()
  await nativeControl('close').completed
  const confirmation=page.getByRole('dialog',{name:'正文还没有保存'})
  await confirmation.waitFor()
  const discard=confirmation.getByRole('button',{name:'放弃修改…'})
  const firstBox=await discard.boundingBox()
  await discard.click()
  const warning=page.getByRole('dialog',{name:'放弃未保存的修改？'})
  await warning.waitFor()
  const finalBox=await warning.getByRole('button',{name:'确认放弃并关闭'}).boundingBox()
  assert.ok(finalBox.x+finalBox.width<firstBox.x,'destructive confirmation must move away from the first click')
  assert.equal(await warning.getByRole('button',{name:'继续编辑'}).evaluate(el=>el===document.activeElement),true)
  await page.keyboard.press('Enter')
  await input('作品名称').waitFor()
  assert.equal(await input('作品名称').inputValue(),'第二部的名字')
  await button('取消').click()
  assert.equal(await draft().inputValue(),latest)
  await databaseCheck(a+last)
  await pass('Failed work switch and close preserve the pending form and draft, with a safe discard default')
  await nativeControl('close').completed
  await confirmation.waitFor()
  await snap('04-write-blocked')
  await folderDialog(confirmation.getByRole('button',{name:'另存副本'}),'选择正文副本保存位置',exportsDir)
  await confirmation.getByRole('status').waitFor()
  const files=await readdir(exportsDir)
  assert.equal(files.length,1)
  assert.equal(await readFile(join(exportsDir,files[0]),'utf8'),latest)
  await release()
  await pass('Real write lock prevents overwrite and closing, but permits verbatim emergency TXT export')
  await confirmation.getByRole('button',{name:'重试并关闭'}).click({noWaitAfter:true})
  await exited()
  await databaseCheck(latest)
  await launch()
  await page.getByRole('button',{name:/^渡口来信/}).first().click()
  await draft().waitFor()
  assert.equal(await draft().inputValue(),latest)
  await page.keyboard.press('Control+f')
  await page.getByRole('textbox',{name:'查找正文'}).or(page.getByRole('searchbox',{name:'查找正文'})).fill('十年后')
  await page.keyboard.press('Escape')
  await page.locator('[data-kind=script] .desk-label').click()
  await page.getByRole('menuitem',{name:'左右拆分',exact:true}).click()
  await page.locator('[data-kind=preview]').waitFor()
  assert.equal(await page.locator('[data-kind=preview] article').textContent(),latest)
  await snap('05-reopen')
  await pass('Retry, exit, third process, library shortcut and comparison panel preserve the latest text')
  await nativeControl('close').completed
  await exited()
  await databaseCheck(latest)
}

async function closeWindow() {
  await nativeControl('close').completed
  await exited()
}
async function createProject() {
  await page.getByRole('button',{name:/^新建项目/}).click()
  await folderDialog(button('选择空文件夹'),'选择空项目文件夹',location)
  await page.getByText(location,{exact:true}).waitFor()
  await input('项目名称').fill('章节试写')
  await button('创建项目').click()
  await input('作品名称').fill(mode==='editorial' ? '远山' : '潮声')
  await button('创建作品').click()
  await draft().waitFor()
  await page.waitForFunction(()=>document.activeElement?.getAttribute('aria-label')==='正文')
  await verifyFixture()
}
async function openProject(legacyDigest) {
  await folderDialog(page.getByRole('button',{name:/^打开项目/}),'打开 vss 项目文件夹',location)
  if (legacyDigest) {
    const upgrade = page.getByRole('dialog', {name:'升级项目', exact:true})
    await upgrade.waitFor()
    await verifyFixture()
    assert.equal(createHash('sha256').update(await readFile(database)).digest('hex'), legacyDigest)
    await upgrade.getByRole('checkbox').check()
    await upgrade.getByRole('button', {name:'备份并升级', exact:true}).click()
  }
  await draft().waitFor()
}
async function hostedWebviewChecks() {
  await launch()
  const native=evidence.launches[0]
  if (!controllerMode) {
    await page.getByRole('heading',{name:'本机项目',exact:true}).waitFor()
    await page.getByText('还没有本机项目',{exact:true}).waitFor()
    const recents=await page.evaluate(async()=>window.__TAURI_INTERNALS__.invoke('list_projects'))
    assert.deepEqual(recents,[])
    evidence.ipc={listProjects:recents.length}
    await pass('Windows HWND and its embedded loopback WebView2 own isolated data; native list_projects returned an empty registry')

    // DOM clicks run the real renderer without a foreground desktop or shell input.
    await button('本机项目中心').evaluate(control=>{
      if (control.disabled) throw Error('Project Center is unavailable')
      control.click()
    })
    const center=page.getByRole('dialog',{name:'本机项目中心',exact:true})
    await center.getByText('0 个项目',{exact:true}).waitFor()
    await center.getByText('没有可显示的本机项目。',{exact:true}).waitFor()
    const registry=await page.evaluate(async()=>window.__TAURI_INTERNALS__.invoke('list_registered_projects'))
    assert.deepEqual(registry,{projects:[],invalidCount:0})
    evidence.ipc.registeredProjects=registry.projects.length
    evidence.ipc.invalidRegistrations=registry.invalidCount
    evidence.projectCenter=true
    await pass('Project Center opened and native list_registered_projects returned the isolated empty catalog')

    await center.getByRole('button',{name:'关闭项目中心',exact:true}).evaluate(control=>control.click())
    await center.waitFor({state:'hidden'})
  }
  assert.deepEqual(await readdir(location),[])
  assert.deepEqual(await readdir(existing),['unrelated.txt'])
  assert.equal(await readFile(join(existing,'unrelated.txt'),'utf8'),'must remain unchanged')
  assert.deepEqual(await readdir(exportsDir),[])
  await nativeControl('close',undefined,undefined,false,[
    '-ExpectedWindow',native.hwnd,'-ExpectedStartTicks',native.startTicks,
  ]).completed
  await exited()
  assert.equal(app.signalCode,null)
  evidence.nativeClose=true
  await pass('The same verified native HWND accepted WM_CLOSE and the application exited normally')
}

const ctx={
  launch,exited,pass,button,input,draft,snap,folderDialog,nativeControl,crashFixture,
  databaseCheck,denyWrites,release,inspectDatabase,location,root,exportsDir,database,exe,
  openProject,createProject,closeWindow,verifyFixture,evidence,
  get page() {return page},
  chapter:name=>page.locator('button[data-chapter-id]').and(button(name)),
  chapterMenu:async name=>button(name+'的章节操作').click(),
}
try {
  if (webviewMode) await hostedWebviewChecks()
  if (mode==='backup') await (await import('./backup-flow.mjs')).run(ctx)
  if (mode==='upgrade-work') await (await import('./upgrade-work-flow.mjs')).run(ctx,resolve(process.argv[5]||''))
  if (mode==='editing') await editingChecks()
  if (mode==='editorial') await (await import('./editorial-flow.mjs')).run(ctx)
  if (mode==='manuscript-picker') await (await import('./manuscript-picker.mjs')).run(ctx)
  if (mode==='core') await coreChecks()
  if (mode==='chapters') await (await import('./chapter-flow.mjs')).run(ctx)
  if (mode==='chapter-failure') await (await import('./chapter-failure.mjs')).run(ctx)
  if (mode==='chapter-legacy') await (await import('./chapter-legacy.mjs')).run(ctx,resolve(process.argv[5]||''))
  if (mode==='chapter-layout') await (await import('./chapter-layout.mjs')).run(ctx)
  if (mode==='history') await (await import('./history-flow.mjs')).run(ctx,resolve(process.argv[5]||''))
  if (mode==='history-structure') await (await import('./history-structure.mjs')).run(ctx)
  if (mode==='history-recovery') await (await import('./history-recovery.mjs')).run(ctx)
  if (mode==='history-performance') await (await import('./history-performance.mjs')).run(ctx)
  if (mode==='history-guards') await (await import('./history-guards.mjs')).run(ctx,resolve(process.argv[5]||''))
  if (mode==='workspace-windows') await (await import('./workspace-windows-flow.mjs')).run(ctx)
  if (mode==='cli-inspect') await (await import('./cli-inspect-flow.mjs')).run(ctx)
  if (mode==='cli-batch-edit') await (await import('./cli-batch-edit-flow.mjs')).run(ctx)
  if (mode==='cli-chapter-structure') await (await import('./cli-chapter-structure-flow.mjs')).run(ctx)
  if (exportMode) await (await import('./export-flow.mjs')).run(ctx)
  const expected={editorial:3,'manuscript-picker':2,webview:1,'webview-cdp':1,export:2,'export-scale':2,'export-pdf':1,backup:3,'upgrade-work':4,'chapter-failure':2,'chapter-legacy':5,'chapter-layout':2,
    history:3,'history-structure':2,'history-recovery':7,'history-performance':2,'history-guards':3,'workspace-windows':3,'cli-inspect':2,
    'cli-batch-edit':2,'cli-chapter-structure':2}
  assert.equal(evidence.exits.length,expected[mode]??3)
  assert.ok(receipts.length>0)
  assert.equal(crashes.length,mode==='history-recovery'?3:0)
  for (const [index,item] of evidence.exits.entries()) {
    const crash=crashes.find(c=>c.launch===index+1)
    assert.equal(item.pid,evidence.launches[index].pid)
    if (crash) {
      assert.equal(item.pid,crash.pid)
      assert.equal(item.code,crash.code)
      assert.equal(item.signal,crash.signal)
    } else assert.equal(item.code,0)
  }
  assert.deepEqual(errors,[])
  evidence.complete=true
  await persist()
  console.log('PASS',evidence.exits.length-crashes.length,'normal exits,',crashes.length,'verified exercise crashes, disk checks complete')
} catch(error) {
  evidence.failure=String(error.stack??error).split('\n').slice(0,32).join('\n').slice(0,1800)
  console.error(evidence.failure)
  if (page && !page.isClosed()) {
    await page.screenshot({path:join(root,'diagnostic.png'),timeout:5000}).catch(()=>{})
    console.error('Visible messages:',await page.locator('[role=alert]').allTextContents().catch(()=>[]))
  }
  process.exitCode=1
} finally {
  await release()
  await persist()
  if (app && app.exitCode===null && app.signalCode===null && !app.killed) {
    ownedChild(app)
    const done=once(app,'exit')
    app.kill()
    await done
    await persist()
  }
  if (browser?.isConnected()) await browser.close().catch(()=>{})
}
