import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { stat, writeFile } from 'node:fs/promises'
import { basename, join, relative, resolve } from 'node:path'
import { cpus, freemem, release, totalmem } from 'node:os'
import { performance } from 'node:perf_hooks'
import { setTimeout as delay } from 'node:timers/promises'

// P0-06-VERSION-HISTORY F03. Run only through writing-smoke's isolated Windows
// development executable, folder picker, WebView2 profile and synthetic project.
// This module never launches an executable itself, touches the OS clipboard,
// deletes evidence, installs a dependency or changes application source/state
// outside the disposable project and the normal theme preference.
const selector = 'textarea.prose[data-document][aria-label="正文"]'
const sha256 = text => createHash('sha256').update(text, 'utf8').digest('hex')
const uiCharacters = text => { let n=0; for (const ch of text) if (!/\s/u.test(ch)) n++; return n }
const milliseconds = start => Number((performance.now()-start).toFixed(3))
const summary = numbers => {
  const sorted=numbers.filter(Number.isFinite).sort((a,b)=>a-b)
  const percentile=p=>sorted[Math.max(0,Math.ceil(sorted.length*p)-1)] ?? null
  return {samples:sorted.length,min:sorted[0]??null,p50:percentile(.5),p95:percentile(.95),max:sorted.at(-1)??null}
}

// Installed only in this test's page. Read browser events, rendered DOM,
// PerformanceEntry objects and frame callbacks; never patch React or Tauri.
function installProbe(editorSelector) {
  const old=window.__vssHistoryPerformance
  old?.dispose()
  const state={timeOrigin:performance.timeOrigin,events:[],states:[],measures:[],longTasks:[],operations:[],dropped:0}
  const listeners=[]
  const observers=[]
  let current=null
  const append=(list,item)=>{ if(list.length<12000) list.push(item); else state.dropped++ }
  const area=()=>document.querySelector(editorSelector)
  const dom=()=>({
    valueCodeUnits:area()?.value.length ?? null,
    chapterId:area()?.dataset.document ?? null,
    count:document.querySelector('button[data-chapter-id][aria-pressed=true] .chapter-count')?.textContent ?? null,
    footer:document.querySelector('.writing-foot')?.textContent ?? null,
    save:document.querySelector('.save-state')?.className ?? null,
  })
  const reactObservation=op=>{
    if (!op || op.reactDomObservedAt!==null) return
    const snapshot=dom()
    // The chapter counter is rendered from React chapter state, independently
    // of the browser textarea.value. It is a commit proxy, not a React profiler.
    if(snapshot.valueCodeUnits===op.expectedCodeUnits && snapshot.count===op.expectedCount) {
      op.reactDomObservedAt=performance.now()
      op.reactDomSnapshot=snapshot
    }
  }
  for(const type of ['beforeinput','input','compositionstart','compositionupdate','compositionend','keydown','keyup']) {
    const handler=event=>{
      if (!(event.target instanceof HTMLTextAreaElement) || !event.target.matches(editorSelector)) return
      const sample={at:performance.now(),type,inputType:event.inputType??null,isTrusted:event.isTrusted,
        isComposing:event.isComposing??null,key:event.key??null,ctrlKey:event.ctrlKey??false,
        committedHello:type==='compositionend' && event.data==='你好',
        dataCodeUnits:typeof event.data==='string'?event.data.length:null,valueCodeUnits:event.target.value.length}
      append(state.events,sample)
      if(current) append(current.events,sample)
      if(type!=='input') return
      const op=current
      if (!op) return
      op.lastInputAt=sample.at
      op.firstInputAt??=sample.at
      // WebView2 can dispatch multiple input events in one multiline insert.
      // Match DOM and frame observations to the final event of that command.
      op.reactDomObservedAt=op.firstFrameAt=op.secondFrameAt=null
      queueMicrotask(()=>{
        if(op.lastInputAt!==sample.at) return
        op.afterInputMicrotaskAt=performance.now()
        op.afterInputMicrotask=dom()
        reactObservation(op)
      })
      requestAnimationFrame(()=>{
        if(op.lastInputAt!==sample.at) return
        op.firstFrameAt=performance.now()
        reactObservation(op)
        requestAnimationFrame(()=>{
          if(op.lastInputAt!==sample.at) return
          op.secondFrameAt=performance.now()
          op.afterTwoFrames=dom()
          reactObservation(op)
        })
      })
    }
    document.addEventListener(type,handler,true)
    listeners.push(()=>document.removeEventListener(type,handler,true))
  }
  let lastSave=dom().save
  append(state.states,{at:performance.now(),save:lastSave})
  const mutation=new MutationObserver(()=>{
    const save=dom().save
    if(save!==lastSave) { lastSave=save; append(state.states,{at:performance.now(),save}) }
    reactObservation(current)
  })
  mutation.observe(document.body,{subtree:true,childList:true,characterData:true,attributes:true,attributeFilter:['class']})
  observers.push(mutation)
  const supported=PerformanceObserver.supportedEntryTypes??[]
  for(const type of ['measure','longtask']) {
    if(!supported.includes(type)) continue
    const observer=new PerformanceObserver(list=>{
      for(const entry of list.getEntries()) append(type==='measure'?state.measures:state.longTasks,{
        name:entry.name,startTime:entry.startTime,duration:entry.duration,entryType:entry.entryType,
      })
    })
    observer.observe({type,buffered:true})
    observers.push(observer)
  }
  state.supportedEntryTypes=supported
  window.__vssHistoryPerformance={
    state,
    arm(spec) {
      current={...spec,armedAt:performance.now(),events:[],firstInputAt:null,lastInputAt:null,
        reactDomObservedAt:null,firstFrameAt:null,secondFrameAt:null}
      append(state.operations,current)
      return current.armedAt
    },
    current:()=>current,
    snapshot:()=>({at:performance.now(),...dom()}),
    read:(full=false)=>({
      // Long multiline inserts yield thousands of browser events. Transfer
      // the full trace once per session, not on every layout and scroll step.
      ...(full?state:{states:state.states}),
      // Direct reads include entries not delivered to PerformanceObserver yet.
      applicationMeasures:performance.getEntriesByType('measure').filter(e=>e.name.startsWith('vss:')).map(e=>({
        name:e.name,startTime:e.startTime,duration:e.duration,entryType:e.entryType,
      })),
    }),
    dispose() { for(const close of listeners) close(); for(const observer of observers) observer.disconnect() },
  }
}

export async function run(ctx) {
  assert.equal(process.platform,'win32','This measures the real Windows WebView2 harness only')
  assert.match(basename(ctx.root),/^vss-writing-[0-9a-f-]+$/i,'A fresh synthetic harness directory is required')
  for(const target of [ctx.location,ctx.database]) {
    const path=relative(resolve(ctx.root),resolve(target))
    assert.ok(path && !path.startsWith('..') && !/^[A-Za-z]:/.test(path),'Fixture must remain under the synthetic root')
  }
  const report={
    taskId:'P0-06-VERSION-HISTORY',role:'F03 Windows window performance and interaction',status:'in_progress',
    startedAt:new Date().toISOString(),fixtureRoot:ctx.root,database:ctx.database,expectedNormalExits:2,
    exitRecordOffset:ctx.evidence.exits.length,
    machine:{osRelease:release(),architecture:process.arch,cpu:cpus()[0]?.model,logicalProcessors:cpus().length,
      totalMemoryBytes:totalmem(),node:process.version,exeSha256:ctx.evidence.exeSha256,
      build:'Isolated Windows development executable; no release-build performance claim.'},
    methodology:{
      runner:'Node performance.now measures awaited Playwright/CDP command wall time, including transport and serialization.',
      startup:'The first process has a fresh isolated WebView2 profile. OS caches are not cleared; first/reopen timings are procedural observations, not a controlled cold-start benchmark.',
      input:'CDP Input.insertText and Input.imeSetComposition use the real WebView2 input/composition pipeline; not a physical keyboard, OS IME candidate UI, or clipboard paste test. No user clipboard is read or written.',
      undo:'Playwright Control+Z / Control+Y dispatch browser keyboard input and exercise the native textarea undo stack; no value setter, custom undo or synthetic DOM input event is used.',
      react:'React observation is the first MutationObserver/microtask/frame read where the React-rendered active chapter counter and textarea length match the expected text. It is a visible DOM commit proxy, not direct React render/commit duration.',
      frames:'Two requestAnimationFrame callbacks following a browser input are renderer scheduling observations; neither proves GPU presentation nor physical display latency.',
      saves:'Automatic save includes the configured idle debounce; manual save starts before Control+S. Clean UI is followed by an independent read-only SQLite SHA-256/body/integrity check. Disk inspection time is recorded separately.',
      ipc:'Read-only vss:* application performance.measure entries observe the actual UI-triggered invoke Promise, including serialization/transport/backend/response. No Tauri function is wrapped and no extra invoke is constructed.',
      largeInput:'The paste-size fixture is a single CDP insertion, not OS clipboard paste. The 6000-LF fixture and a normal unbroken paragraph have equal UTF-16 lengths and are reported separately.',
      dpi:'CDP device metrics simulate CSS viewport/deviceScaleFactor inside WebView2; they do not change native Windows monitor DPI or validate mixed-monitor movement.',
      budgets:'No machine-independent latency threshold is invented. Timeouts detect a stalled interaction; measured values and exact sample counts remain available for review.',
      overhead:'Event listeners, MutationObserver, PerformanceObserver, DOM reads and the CDP connection add observation overhead; no uninstrumented baseline or subtraction is claimed.',
      preservation:'Always retain the synthetic project, isolated profile, SQLite/WAL files, report and screenshots, including after failure.',
    },
    launches:[],inputs:[],saves:[],disk:[],history:[],layouts:[],screenshots:[],rendererSessions:[],limitations:[],
  }
  ctx.evidence.historyPerformance=report
  const reportPath=join(ctx.root,'history-performance.json')
  let cdp,originalTheme,currentText='',chapterId
  const page=()=>ctx.page
  const byId=id=>page().getByTestId(id)
  const now=()=>page().evaluate(()=>performance.now())
  const browserState=(full=false)=>page().evaluate(value=>window.__vssHistoryPerformance.read(value),full)
  const frames=()=>page().evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done(performance.now())))))
  async function persist() { await writeFile(reportPath,JSON.stringify(report),'utf8') }
  async function screenshot(name) {
    await ctx.snap(name)
    report.screenshots.push({name,path:join(ctx.root,name+'.png'),at:new Date().toISOString(),
      freePhysicalMiB:Math.round(freemem()/1048576), runnerWorkingMiB:Math.round(process.memoryUsage().rss/1048576)})
  }
  async function collectSession(label) {
    if(page() && !page().isClosed()) report.rendererSessions.push({label,...await browserState(true)})
    await persist()
  }
  async function install() {
    await page().evaluate(installProbe,selector)
    cdp=await page().context().newCDPSession(page())
    chapterId=await ctx.draft().getAttribute('data-document')
    assert.ok(chapterId,'Editor must expose its active synthetic chapter ID')
  }
  async function fileSizes() {
    const result=[]
    for(const suffix of ['','-wal','-shm']) {
      const path=ctx.database+suffix
      try { const info=await stat(path); result.push({path,bytes:info.size}) }
      catch(error) { if(error.code!=='ENOENT') throw error; result.push({path,bytes:null,absent:true}) }
    }
    return result
  }
  async function disk(label,expected=currentText) {
    const started=performance.now()
    const result=JSON.parse(await ctx.inspectDatabase([
      'import hashlib,json,pathlib,sqlite3,sys',
      "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True,timeout=5)",
      'assert db.execute("PRAGMA application_id").fetchone()==(0x56535344,)',
      'assert db.execute("PRAGMA integrity_check").fetchone()==("ok",)',
      'assert not db.execute("PRAGMA foreign_key_check").fetchall()',
      'chapter='+JSON.stringify(chapterId),
      'rows=db.execute("SELECT b.content_json,b.revision,i.document_id FROM document_items i JOIN content_blocks b ON b.id=i.standalone_content_block_id AND b.owner_document_id=i.document_id WHERE i.id=? AND b.deleted_at IS NULL",(chapter,)).fetchall()',
      'assert len(rows)==1',
      'body,revision,document=rows[0]',
      'text=json.loads(body)["text"]',
      'assert isinstance(text,str)',
      'print(json.dumps({"sha256":hashlib.sha256(text.encode("utf-8")).hexdigest(),"utf8Bytes":len(text.encode("utf-8")),"unicodeCodePoints":len(text),"lfCount":text.count("\\n"),"revision":revision,"documentId":document,"chapterId":chapter,"receipts":db.execute("SELECT count(*) FROM command_receipts").fetchone()[0],"schemaVersion":db.execute("PRAGMA user_version").fetchone()[0]}))',
      'db.close()',
    ]))
    assert.equal(result.sha256,sha256(expected),label+': saved body differs from the complete expected UTF-8 text')
    assert.equal(result.utf8Bytes,Buffer.byteLength(expected,'utf8'))
    assert.equal(result.lfCount,(expected.match(/\n/g)??[]).length)
    const receipt={label,at:new Date().toISOString(),inspectWallMs:milliseconds(started),...result,files:await fileSizes()}
    report.disk.push(receipt)
    return receipt
  }
  async function inputOperation(label,text,{replace=false,action}={}) {
    await ctx.draft().focus()
    if(replace) await page().keyboard.press('Control+a')
    const expected=replace?text:currentText+text
    const armedAt=await page().evaluate(spec=>window.__vssHistoryPerformance.arm(spec),{
      label,expectedCodeUnits:expected.length,expectedCount:uiCharacters(expected).toLocaleString('zh-CN'),
    })
    const started=performance.now()
    if(action) await action()
    else await cdp.send('Input.insertText',{text})
    const runnerCommandMs=milliseconds(started)
    await page().waitForFunction(()=>{
      const op=window.__vssHistoryPerformance.current()
      return op && op.secondFrameAt!==null && op.reactDomObservedAt!==null
    },null,{timeout:180000})
    assert.equal(await ctx.draft().inputValue(),expected,label+': complete textarea value mismatch')
    const observed=await page().evaluate(()=>window.__vssHistoryPerformance.current())
    assert.ok(observed.events.some(event=>event.type==='input'&&event.isTrusted),label+': no trusted browser input')
    const beforeInputs=observed.events.filter(event=>event.type==='beforeinput')
    currentText=expected
    const item={label,method:action?'browser keyboard':'CDP Input.insertText',replace,at:new Date().toISOString(),
      utf16CodeUnits:expected.length,utf8Bytes:Buffer.byteLength(expected,'utf8'),lfCount:(expected.match(/\n/g)??[]).length,
      expectedSha256:sha256(expected),runnerMonotonicStartedAtMs:started,runnerCommandMs,
      runnerThroughTwoFramesAndBodyReadMs:milliseconds(started),
      browserArmToBeforeInputMs:beforeInputs.length?beforeInputs[0].at-armedAt:null,
      browserBeforeInputToInputMs:beforeInputs.length?observed.lastInputAt-beforeInputs.at(-1).at:null,
      browserArmToFirstInputMs:observed.firstInputAt-armedAt,
      browserInputToReactDomObservationMs:observed.reactDomObservedAt-observed.lastInputAt,
      browserInputToFirstFrameMs:observed.firstFrameAt-observed.lastInputAt,
      browserInputToTwoFramesMs:observed.secondFrameAt-observed.lastInputAt,observed}
    report.inputs.push(item)
    return item
  }
  async function saved(label,mode,origin) {
    const started=performance.now(),browserStarted=await now()
    const before=await page().locator('.save-state').getAttribute('class')
    if(mode==='manual') {
      assert.match(before,/\b(dirty|saving)\b/,label+': manual-save fixture was already clean')
      await ctx.draft().focus()
      await page().keyboard.press('Control+s')
    }
    await page().locator('.save-state.clean').waitFor({timeout:120000})
    const browserFinished=await now()
    const snapshot=await browserState()
    const lastInput=origin?.observed.lastInputAt??browserStarted
    const clean=snapshot.states.find(state=>state.at>=lastInput&&/\bclean\b/.test(state.save??''))
    const item={label,mode,before,runnerWaitOrManualShortcutToCleanMs:milliseconds(started),
      runnerInjectionStartToCleanConfirmationMs:origin?milliseconds(origin.runnerMonotonicStartedAtMs):null,
      browserShortcutOrWaitStartToConfirmationMs:browserFinished-browserStarted,
      browserLastInputToCleanObservedMs:clean?clean.at-lastInput:null,
      browserInjectionArmToCleanObservedMs:clean&&origin?clean.at-origin.observed.armedAt:null,
      relevantApplicationMeasures:snapshot.applicationMeasures.filter(entry=>entry.startTime>=lastInput&&entry.startTime<=browserFinished),
      diskCheck:null}
    report.saves.push(item)
    item.diskCheck=await disk(label)
    await persist()
    return item.diskCheck
  }
  async function historyVisible(visible) {
    if(await byId('history-pane').isVisible()!==visible) await byId('open-history').click()
    await byId('history-pane').waitFor({state:visible?'visible':'hidden'})
  }
  async function nameVersion(name) {
    await historyVisible(true)
    await byId('history-name').click()
    await byId('name-input').fill(name)
    await byId('note-input').fill('F03 合成性能样本；保留原文与测试证据。')
    await byId('history-confirm').click()
    await byId('history-dialog').waitFor({state:'hidden'})
    await byId('history-row').filter({hasText:name}).waitFor()
    await historyVisible(false)
  }
  async function interaction(label,action,ready) {
    const browserStarted=await now(),started=performance.now()
    await action()
    const runnerActionMs=milliseconds(started)
    if(ready) await ready()
    const browserTwoFramesAt=await frames()
    const state=await browserState()
    const entry={label,browserStarted,browserTwoFramesAt,runnerActionMs,runnerReadyAndTwoFramesMs:milliseconds(started),
      browserReadyAndTwoFramesMs:browserTwoFramesAt-browserStarted,
      applicationMeasures:state.applicationMeasures.filter(item=>item.startTime>=browserStarted&&item.startTime<=browserTwoFramesAt)}
    report.history.push(entry)
    return entry
  }
  async function theme(value) {
    const actual=await page().locator('[data-theme]').first().getAttribute('data-theme')
    if(actual!==value) {
      // The history editor can occupy the former properties area.
      await ctx.button('视图').click()
      await page().getByRole('menuitem',{name:value==='light'?'切换浅色主题':'切换深色主题',exact:true}).click()
    }
    await page().locator('[data-theme='+value+']').waitFor()
  }
  async function layout(label,config,light) {
    const targetTheme=light?'light':'dark'
    const actualTheme=await page().locator('[data-theme]').first().getAttribute('data-theme')
    const reopenCompare=await byId('history-compare').isVisible() && actualTheme!==targetTheme
    // A modal makes the main theme button inert. Close and reopen through the
    // visible UI instead of dispatching an event through the modal barrier.
    if(reopenCompare) {
      await page().getByRole('dialog',{name:'版本对比',exact:true}).getByRole('button',{name:'关闭对话框',exact:true}).click()
      await byId('history-compare').waitFor({state:'hidden'})
      await cdp.send('Emulation.clearDeviceMetricsOverride')
    }
    if(actualTheme!==targetTheme && !reopenCompare) await cdp.send('Emulation.clearDeviceMetricsOverride')
    await theme(targetTheme)
    if(reopenCompare) await interaction('reopen diff for '+label,()=>byId('history-compare-open').click(),async()=>{
      await byId('history-compare').waitFor()
      await page().waitForFunction(()=>document.querySelector('[data-testid=history-compare]')?.getAttribute('aria-busy')==='false')
      await byId('history-compare-left').waitFor()
    })
    if(config) await cdp.send('Emulation.setDeviceMetricsOverride',{...config,mobile:false})
    else await cdp.send('Emulation.clearDeviceMetricsOverride')
    await frames()
    const geometry=await page().evaluate(()=>({
      innerWidth,innerHeight,devicePixelRatio,
      theme:document.querySelector('[data-theme]')?.getAttribute('data-theme'),
      controls:[...document.querySelectorAll('[data-testid=history-pane] button,[data-testid=history-pane] input,[data-testid=history-pane] select,[data-testid=history-compare] button')].map(el=>{
        const rect=el.getBoundingClientRect()
        return {testId:el.getAttribute('data-testid'),label:el.getAttribute('aria-label')||el.textContent?.trim(),
          x:rect.x,y:rect.y,width:rect.width,height:rect.height,disabled:el.disabled,
          intersectsViewport:rect.width>0&&rect.height>0&&rect.right>0&&rect.bottom>0&&rect.x<innerWidth&&rect.y<innerHeight}
      }),
      regions:[...document.querySelectorAll('[data-testid=history-pane],[data-testid=history-compare],.vh-dialog')].map(el=>({
        name:el.getAttribute('data-testid')||el.className,clientWidth:el.clientWidth,scrollWidth:el.scrollWidth,
        clientHeight:el.clientHeight,scrollHeight:el.scrollHeight,
      })),
    }))
    if(config) {
      assert.equal(geometry.innerWidth,config.width)
      assert.equal(geometry.innerHeight,config.height)
      // WebView2 can expose a device ratio of 1.0000000298023224 for 1x on a
      // 144-DPI host. Require equal scale at float precision AND equal device
      // pixel counts on both axes. Preserve the unrounded reading in evidence.
      assert.equal(Math.fround(geometry.devicePixelRatio),Math.fround(config.deviceScaleFactor))
      for(const length of [config.width,config.height]) {
        assert.equal(Math.round(length*geometry.devicePixelRatio),Math.round(length*config.deviceScaleFactor))
      }
    }
    assert.equal(geometry.theme,targetTheme)
    for(const area of geometry.regions){
      assert.ok(area.clientWidth>0 && area.clientHeight>0,label+': '+area.name+' must be visible')
      assert.ok(area.scrollWidth<=area.clientWidth+1,label+': '+area.name+' overflowed horizontally')
    }
    report.layouts.push({label,simulation:config??'original metrics',...geometry})
    await screenshot(label)
  }

  try {
    let started=performance.now()
    await ctx.launch()
    report.launches.push({label:'first process to ready library',runnerWallMs:milliseconds(started),webview:ctx.evidence.webview})
    originalTheme=await page().locator('[data-theme]').first().getAttribute('data-theme')
    started=performance.now()
    await ctx.createProject()
    report.launches.push({label:'native folder selection and synthetic project/work creation to editor',runnerWallMs:milliseconds(started)})
    await install()
    await screenshot('f03-01-startup')
    const base='　潮声里，纸船停在岸边。 𠮷 e\u0301 👩‍💻\n\n'
    let insertion=await inputOperation('baseline automatic save',base)
    const baseline=await saved('baseline automatic save','automatic',insertion)
    assert.ok((await browserState()).applicationMeasures.some(entry=>entry.name==='vss:save_document'),
      'Expected the application read-only vss:save_document performance.measure instrumentation')

    // Keep the composition active beyond the ordinary debounce and explicitly
    // request a manual save. Neither partial text nor a revision may commit.
    await ctx.draft().focus()
    await page().keyboard.press('Control+End')
    const compositionStart=await now()
    await page().evaluate(spec=>window.__vssHistoryPerformance.arm(spec),{
      label:'held Chinese composition',expectedCodeUnits:base.length+5,
      expectedCount:uiCharacters(base+'nihao').toLocaleString('zh-CN'),
    })
    await cdp.send('Input.imeSetComposition',{text:'nihao',selectionStart:5,selectionEnd:5})
    assert.equal(await ctx.draft().inputValue(),base+'nihao')
    await delay(1100)
    await page().keyboard.press('Control+s')
    const during=await disk('composition remains uncommitted',base)
    assert.equal(during.revision,baseline.revision)
    assert.equal(during.receipts,baseline.receipts)
    const composingState=await browserState(true)
    assert.ok(composingState.events.some(event=>event.at>=compositionStart&&event.type==='compositionstart'&&event.isTrusted))
    assert.equal(composingState.applicationMeasures.filter(entry=>entry.startTime>=compositionStart&&entry.name==='vss:save_document').length,0)
    report.history.push({label:'composition guard',heldMs:1100,compositionStart,revisionBefore:baseline.revision,
      revisionDuring:during.revision,receiptCountBefore:baseline.receipts,receiptCountDuring:during.receipts,
      saveState:await page().locator('.save-state').getAttribute('class'),
      observed:await page().evaluate(()=>window.__vssHistoryPerformance.current())})
    await screenshot('f03-02-composition-held')
    insertion=await inputOperation('Chinese composition commit','你好')
    await saved('Chinese composition commit','automatic',insertion)
    const compositionEvents=(await browserState(true)).events.filter(event=>event.at>=compositionStart)
    const ends=compositionEvents.filter(event=>event.type==='compositionend')
    assert.equal(ends.length,1,'the composition must finish exactly once')
    assert.equal(ends[0].committedHello,true,'the final composition must match the committed text')
    const completed=compositionEvents.filter(event=>event.type==='input' && event.inputType==='insertCompositionText')
    assert.ok(completed.length>=2 && completed.every(event=>event.isTrusted && event.isComposing))
    assert.ok(completed.at(-1).at<=ends[0].at)
    // isTrusted is a browser provenance signal, not a flag a test can set.
    // Preserve the result separately from the byte-level IME guard checks.
    report.compositionEnd={isTrusted:ends[0].isTrusted, trustedInputEvents:completed.length,
      finalValueCodeUnits:ends[0].dataCodeUnits, transport:'CDP Input.imeSetComposition + Input.insertText'}
    if (!ends[0].isTrusted) report.limitations.push('WebView2 delivered compositionend with isTrusted=false. Physical IME confirmation is unverified.')
    await ctx.pass('F03 WebView2 composition blocks idle/manual saves and commits the complete Chinese text once')

    // A real browser undo/redo, rather than fill(), validates the native stack.
    const composed=currentText
    insertion=await inputOperation('native Control+Z',base,{replace:true,action:async()=>page().keyboard.press('Control+z')})
    assert.equal(currentText,base)
    await saved('native undo automatic save','automatic',insertion)
    insertion=await inputOperation('native Control+Y',composed,{replace:true,action:async()=>page().keyboard.press('Control+y')})
    await saved('native redo automatic save','automatic',insertion)
    const nativeEvents=(await browserState(true)).events
    assert.ok(nativeEvents.some(event=>event.type==='input'&&event.inputType==='historyUndo'))
    assert.ok(nativeEvents.some(event=>event.type==='input'&&event.inputType==='historyRedo'))
    await nameVersion('F03 中文与撤销基线')

    const continuousStart=performance.now(),continuous=[]
    for(let index=0;index<24;index++) continuous.push(await inputOperation('continuous '+String(index+1).padStart(2,'0'),'潮'))
    report.continuous={count:continuous.length,runnerTotalMs:milliseconds(continuousStart),
      pacing:'Sequential CDP insertions; each awaits the observed React DOM count and two frames. No human typing-speed claim.',
      commandMs:summary(continuous.map(item=>item.runnerCommandMs)),
      inputToReactDomObservationMs:summary(continuous.map(item=>item.browserInputToReactDomObservationMs)),
      inputToTwoFramesMs:summary(continuous.map(item=>item.browserInputToTwoFramesMs))}
    await saved('continuous text automatic save','automatic',continuous.at(-1))
    insertion=await inputOperation('manual save pending suffix','手动保存的最后一句。')
    await saved('manual Control+S wall clock','manual',insertion)
    await ctx.pass('F03 native undo/redo, continuous trusted input and manual/automatic saves preserve exact text')

    const paste='　大段粘贴样本，保留中文标点、空格与 Unicode：𠮷 e\u0301 👩‍💻。\n'.repeat(1600)+'粘贴末尾。'
    insertion=await inputOperation('paste-size single insertion',paste,{replace:true})
    await saved('paste-size automatic save','automatic',insertion)
    await screenshot('f03-03-paste-size')
    const hardBreaks='段落与换行  𠮷 e\u0301 👩‍💻\n\n'.repeat(3000)+'最后一行。'
    assert.equal((hardBreaks.match(/\n/g)??[]).length,6000)
    insertion=await inputOperation('6000 LF single insertion',hardBreaks,{replace:true})
    await saved('6000 LF automatic save','automatic',insertion)
    await nameVersion('F03 六千换行')
    await screenshot('f03-04-6000-lf')
    const sentence='正常长段保持连续书写，潮水沿着石阶慢慢退去。'
    const normal=sentence.repeat(Math.ceil(hardBreaks.length/sentence.length)).slice(0,hardBreaks.length)
    assert.equal(normal.length,hardBreaks.length)
    assert.equal(normal.includes('\n'),false)
    insertion=await inputOperation('normal long paragraph equal UTF16 length',normal,{replace:true})
    await saved('normal long paragraph automatic save','automatic',insertion)
    await nameVersion('F03 正常长段')
    await screenshot('f03-05-normal-long-paragraph')
    await ctx.pass('F03 paste-size, 6000-LF and equal-length normal-paragraph timings include complete disk hashes')

    const historyStart=await now()
    await interaction('history list UI open',()=>historyVisible(true),()=>byId('history-row').first().waitFor())
    await byId('history-preview').waitFor()
    const listState=await browserState()
    report.history.push({label:'history list actual application IPC measures',since:historyStart,
      // Include prior naming-triggered list loads, clearly retaining their start
      // times, because an already mounted pane may not reload on open.
      allListCalls:listState.applicationMeasures.filter(entry=>entry.name==='vss:history_list'),
      visibleRows:await byId('history-row').count()})
    assert.ok(listState.applicationMeasures.some(entry=>entry.name==='vss:history_list'),
      'Expected the application read-only vss:history_list performance.measure instrumentation')
    await interaction('history named type filter',()=>byId('history-filter').selectOption('manual'),async()=>{
      await page().waitForFunction(()=>document.querySelectorAll('[data-testid=history-row]').length===3)
    })
    await interaction('history name search',()=>byId('history-search').fill('六千'),async()=>{
      await page().waitForFunction(()=>document.querySelectorAll('[data-testid=history-row]').length===1)
    })
    await byId('history-search').fill('')
    await byId('history-filter').selectOption('all')
    await interaction('history keyboard End selection',()=>byId('history-row').first().press('End'),async()=>{
      await page().waitForFunction(()=>{
        const rows=[...document.querySelectorAll('[data-testid=history-row]')]
        return rows.length>0 && rows.at(-1).getAttribute('aria-pressed')==='true'
      })
    })
    await interaction('select named 6000-LF history preview',()=>byId('history-row').filter({hasText:'F03 六千换行'}).click(),async()=>{
      await page().waitForFunction(text=>document.querySelector('[data-testid=history-preview]')?.textContent===text,hardBreaks)
    })
    assert.equal(await byId('history-preview').textContent(),hardBreaks)
    assert.ok((await browserState()).applicationMeasures.some(entry=>entry.name==='vss:history_preview'),
      'Expected the application read-only vss:history_preview performance.measure instrumentation')
    await byId('history-target').selectOption('')
    await layout('f03-06-history-dark',null,false)
    await layout('f03-07-history-light-narrow',{width:790,height:550,deviceScaleFactor:1},true)
    await layout('f03-08-history-dark-dpi150',{width:1180,height:780,deviceScaleFactor:1.5},false)
    await cdp.send('Emulation.clearDeviceMetricsOverride')
    await interaction('history diff open through worker and two frames',()=>byId('history-compare-open').click(),async()=>{
      await byId('history-compare').waitFor()
      await page().waitForFunction(()=>document.querySelector('[data-testid=history-compare]')?.getAttribute('aria-busy')==='false')
      await byId('history-compare-left').waitFor()
      await byId('history-compare-right').waitFor()
    })
    const compare=byId('history-compare')
    assert.equal(await compare.getByRole('alert').count(),0)
    const left=byId('history-compare-left'),right=byId('history-compare-right')
    for (const pane of [left,right]) {
      const visible=await pane.locator('.hc-text').allTextContents()
      assert.ok(visible.join('').length>1000,'Unmatched long drafts must show substantial text together on page one')
    }
    report.history.push({label:'diff rendered page scope',leftMountedCodeUnits:(await left.textContent()).length,
      rightMountedCodeUnits:(await right.textContent()).length,sourceLeftCodeUnits:hardBreaks.length,
      sourceRightCodeUnits:normal.length,pages:await compare.locator('.hc-pages').count()?await compare.locator('.hc-pages').textContent():null,
      note:'Paged diff mounts one page. Full body preservation is checked in the history preview and SQLite; mounted page length is not reported as the complete diff length.'})
    await interaction('diff next change keyboard F7',()=>left.press('F7'))
    await interaction('diff previous change keyboard Shift+F7',()=>left.press('Shift+F7'))
    await interaction('diff next change button',()=>compare.getByRole('button',{name:'下一处差异',exact:true}).click())
    await interaction('diff previous change button',()=>compare.getByRole('button',{name:'上一处差异',exact:true}).click())
    const nextPage=compare.getByRole('button',{name:'下一页正文',exact:true})
    if(await nextPage.count() && await nextPage.isEnabled()) {
      await interaction('diff next text page',()=>nextPage.click())
      await interaction('diff previous text page',()=>compare.getByRole('button',{name:'上一页正文',exact:true}).click())
    }
    // Check the text that really made it through the worker and each mounted
    // WebView page, including whitespace hidden behind visible glyphs.
    const pageLengths=[]
    let oldText='',newText=''
    for (;;) {
      const oldPage=(await left.locator('.hc-text').allTextContents()).join('')
      const newPage=(await right.locator('.hc-text').allTextContents()).join('')
      assert.ok(oldPage.length && newPage.length,'A full rewrite must not strand a column on page '+(pageLengths.length+1))
      oldText+=oldPage
      newText+=newPage
      pageLengths.push([oldPage.length,newPage.length])
      assert.ok(oldText.length<=hardBreaks.length && newText.length<=normal.length,'Unexpected repeated diff page')
      if(await nextPage.isDisabled()) break
      await nextPage.click()
    }
    assert.equal(sha256(oldText),sha256(hardBreaks))
    assert.equal(sha256(newText),sha256(normal))
    report.history.push({label:'all diff pages in WebView',pageLengths,leftSha256:sha256(oldText),rightSha256:sha256(newText)})
    await screenshot('f03-09-compare-last-page')
    await left.press('F7')
    await compare.locator('.hc-pages span').filter({hasText:/^第 1 \//}).waitFor()
    await left.hover()
    await interaction('diff synchronized wheel scroll',()=>page().mouse.wheel(0,420))
    report.history.push({label:'diff synchronized scroll positions',left:await left.evaluate(el=>({top:el.scrollTop,max:el.scrollHeight-el.clientHeight})),
      right:await right.evaluate(el=>({top:el.scrollTop,max:el.scrollHeight-el.clientHeight}))})
    await interaction('diff disable scroll sync',()=>compare.getByRole('button',{name:'同步滚动',exact:true}).click())
    assert.equal(await compare.getByRole('button',{name:'同步滚动',exact:true}).getAttribute('aria-pressed'),'false')
    await interaction('diff enable scroll sync',()=>compare.getByRole('button',{name:'同步滚动',exact:true}).click())
    await layout('f03-09-compare-dark',null,false)
    await layout('f03-10-compare-light-narrow',{width:790,height:550,deviceScaleFactor:1},true)
    await layout('f03-11-compare-dark-dpi150',{width:1180,height:780,deviceScaleFactor:1.5},false)
    await layout('f03-12-compare-light-dpi200',{width:1180,height:780,deviceScaleFactor:2},true)
    await cdp.send('Emulation.clearDeviceMetricsOverride')
    await page().getByRole('dialog',{name:'版本对比',exact:true}).getByRole('button',{name:'关闭对话框',exact:true}).click()
    await byId('history-compare').waitFor({state:'hidden'})
    await historyVisible(false)
    await theme(originalTheme)
    await screenshot('f03-13-restored-metrics-theme')
    report.restoredBeforeClose=await page().evaluate(()=>({innerWidth,innerHeight,devicePixelRatio,theme:document.querySelector('[data-theme]')?.getAttribute('data-theme')}))
    assert.equal(report.restoredBeforeClose.devicePixelRatio,ctx.evidence.webview.scale)
    assert.equal(report.restoredBeforeClose.innerWidth,ctx.evidence.webview.width)
    assert.equal(report.restoredBeforeClose.innerHeight,ctx.evidence.webview.height)
    assert.equal(report.restoredBeforeClose.theme,originalTheme)
    await disk('after history and diff interactions')
    await collectSession('first Windows process')
    await cdp.detach(); cdp=undefined
    started=performance.now()
    await ctx.closeWindow()
    report.launches.push({label:'first process native close and clean exit',runnerWallMs:milliseconds(started)})
    await ctx.pass('F03 history IPC, diff navigation, themes, narrow viewport and simulated DPI retain the current body')

    started=performance.now()
    await ctx.launch()
    const readyMs=milliseconds(started)
    await ctx.openProject()
    const reopenMs=milliseconds(started)
    await install()
    assert.equal(await ctx.draft().inputValue(),currentText)
    report.launches.push({label:'second process reopen',libraryReadyWallMs:readyMs,
      libraryPlusNativeFolderOpenToExactEditorWallMs:reopenMs,webview:ctx.evidence.webview})
    await disk('second process exact reopened body')
    await screenshot('f03-14-reopened')
    await interaction('reopened history list',()=>historyVisible(true),()=>byId('history-row').filter({hasText:'F03 六千换行'}).waitFor())
    await historyVisible(false)
    await collectSession('second Windows process')
    await cdp.detach(); cdp=undefined
    await ctx.closeWindow()
    await disk('after second process clean exit')
    report.finishedAt=new Date().toISOString()
    report.status='validation'
    report.inputSummary={
      commandMs:summary(report.inputs.map(item=>item.runnerCommandMs)),
      inputToReactDomObservationMs:summary(report.inputs.map(item=>item.browserInputToReactDomObservationMs)),
      inputToTwoFramesMs:summary(report.inputs.map(item=>item.browserInputToTwoFramesMs)),
      note:'Heterogeneous samples are retained individually; aggregate percentiles are descriptive only, not a typing latency benchmark.',
    }
    await ctx.pass('F03 second process reopens the complete normal long paragraph and retained named history')
  } catch(error) {
    report.status='blocked'
    report.failure=String(error.stack??error).slice(0,1200)
    if(page()&&!page().isClosed()) {
      await screenshot('f03-diagnostic').catch(()=>{})
      await collectSession('failure observation').catch(()=>{})
    }
    throw error
  } finally {
    if(cdp) {
      await cdp.send('Emulation.clearDeviceMetricsOverride').catch(error=>report.limitations.push('Could not restore CDP metrics: '+String(error)))
      await cdp.detach().catch(()=>{})
    }
    if(page()&&!page().isClosed()) {
      // If a modal prevents the normal theme button after failure, preserve the
      // diagnostic and report restoration failure instead of bypassing the UI.
      if(originalTheme) await theme(originalTheme).catch(error=>report.limitations.push('Could not restore original theme through UI: '+String(error)))
      await page().evaluate(()=>window.__vssHistoryPerformance?.dispose()).catch(()=>{})
    }
    report.evidencePreserved=true
    report.processExits=ctx.evidence.exits.slice(report.exitRecordOffset)
    report.observedNormalExits=report.processExits.filter(exit=>exit.code===0).length
    await persist()
  }
}
