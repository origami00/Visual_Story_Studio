// One Chromium page, one SQLite connection and generated local manuscripts.
// Emit counts and elapsed times only. No production files or automatic budgets.
import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

await runStudio(async({page,open,commands,ready,samples,openMs})=>{
  const {longDocument,chaptersPerWork}=ready
  const button=name=>page.getByRole('button',{name,exact:true})
  const prose=page.locator('textarea.prose')
  const cdp=await page.context().newCDPSession(page)
  await cdp.send('Performance.enable')
  const heap=async()=>Object.fromEntries((await cdp.send('Performance.getMetrics')).metrics
    .filter(m=>['JSHeapUsedSize','JSHeapTotalSize','Nodes','Documents'].includes(m.name)).map(m=>[m.name,m.value]))
  const initialHeap=await heap()
  const work=page.getByLabel('当前作品',{exact:true}).first()
  if(await work.inputValue()!==longDocument)await work.selectOption(longDocument)
  await page.waitForFunction(()=>document.querySelector('textarea.prose')?.value.endsWith('史'))
  const initial=await prose.inputValue()
  assert.ok(initial.length>=100000)
  // Each trusted key dispatch is sampled through a second animation frame in
  // the visible editor. The elapsed value includes an intervening paint opportunity.
  await prose.focus();await prose.press('Control+End')
  await page.evaluate(()=>{
    window.largeInput=[]
    document.querySelector('textarea.prose').addEventListener('input',e=>{
      const stamp=e.timeStamp
      requestAnimationFrame(()=>requestAnimationFrame(()=>window.largeInput.push(performance.now()-stamp)))
    })
  })
  await cdp.send('Profiler.enable')
  await cdp.send('Profiler.setSamplingInterval',{interval:1000})
  await cdp.send('Profiler.start')
  const acknowledgements=[]
  for(let i=0;i<12;i++){
    const start=performance.now();await page.keyboard.insertText('帆')
    acknowledgements.push(performance.now()-start)
    await page.waitForFunction(n=>window.largeInput.length>=n,i+1)
  }
  const {profile}=await cdp.send('Profiler.stop')
  const functions=new Map(profile.nodes.map(n=>[n.id,n.callFrame]))
  const sourceMs=new Map()
  for(const [i,id] of (profile.samples??[]).entries()){
    const frame=functions.get(id)
    if(!frame?.url.includes('/src/'))continue
    const name=frame.functionName+' @ '+new URL(frame.url).pathname
    sourceMs.set(name,(sourceMs.get(name)??0)+(profile.timeDeltas[i]??0)/1000)
  }
  const appCpuMs=Object.fromEntries([...sourceMs].sort((a,b)=>b[1]-a[1]).slice(0,8))
  const latencies=await page.evaluate(()=>window.largeInput)
  assert.equal(await prose.inputValue(),initial+'帆'.repeat(12))
  const saveStart=performance.now();await prose.press('Control+s')
  await page.locator('button.save-state.clean').waitFor()
  assert.ok(commands.includes('save_document'))
  const saveMs=performance.now()-saveStart
  const reopened=performance.now();await open()
  await page.waitForFunction(()=>document.querySelector('textarea.prose')?.value.endsWith('帆'.repeat(12)))
  const reopenMs=performance.now()-reopened
  assert.equal(await prose.inputValue(),initial+'帆'.repeat(12))
  const searchStart=performance.now()
  await button('视图').click();await page.getByRole('menuitem',{name:'跨章节查找与替换',exact:true}).click()
  await page.getByLabel('跨章查找内容').fill('合成检索标记')
  await button('查找并预览').click();await page.locator('.work-search-status').filter({hasText:'共 '+chaptersPerWork+' 处'}).waitFor()
  const searchMs=performance.now()-searchStart
  assert.equal(await page.locator('.work-search-results article').count(),30)
  for(let offset=30;offset<chaptersPerWork;offset+=30){
    await button('下一页').click()
    await page.waitForFunction(index=>document.querySelector('.work-search-results article strong')?.textContent==='合成章 '+String(index+1).padStart(3,'0'),offset)
  }
  assert.equal(await page.locator('.work-search-results article').count(),(chaptersPerWork-1)%30+1)
  await button('定位正文').last().click()
  await page.waitForFunction(i=>document.querySelector('textarea.prose')?.value.includes('/'+i+' '),chaptersPerWork-1)
  const structureStart=performance.now()
  await page.getByTestId('open-story').click();await button('选择模板').click();await button('创建并使用模板').click()
  await button('新建根节点').click();await page.getByLabel('节点名称',{exact:true}).fill('合成卷末')
  await button('保存节点').click();await page.locator('.node-choice').filter({hasText:'合成卷末'}).waitFor()
  const structureMs=performance.now()-structureStart
  await button('关闭').click();await open()
  await page.getByTestId('open-story').click();await page.locator('.node-choice').filter({hasText:'合成卷末'}).waitFor()
  await button('关闭').click()
  await button('合成章 001').click()
  await page.waitForFunction(()=>document.querySelector('textarea.prose')?.value.endsWith('帆'.repeat(12)))
  const historyStart=performance.now()
  await page.getByTestId('open-history').click();await page.getByTestId('history-row').first().click()
  const preview=page.getByTestId('history-preview');await preview.waitFor()
  assert.ok((await preview.textContent()).startsWith('合成检索标记'))
  const historyMs=performance.now()-historyStart
  await button('文稿').click();await page.getByRole('menuitem',{name:/^打开剧本 · 合成剧本/}).first().click()
  const script=page.locator('textarea[data-sp-key]')
  await script.first().waitFor();assert.equal(await script.count(),12)
  await script.last().fill('合成镜头收尾');await button('保存剧本').click()
  await button('关闭剧本').click()
  await open();await button('文稿').click();await page.getByRole('menuitem',{name:/^打开剧本 · 合成剧本/}).first().click()
  await page.waitForFunction(()=>[...document.querySelectorAll('textarea[data-sp-key]')].at(-1)?.value==='合成镜头收尾')
  const finalHeap=await heap()
  await cdp.detach()
  const percentile=(v,p)=>[...v].sort((a,b)=>a-b)[Math.ceil(v.length*p)-1]
  const elapsed=(v)=>({samples:v.length,p50Ms:percentile(v,.5),p95Ms:percentile(v,.95)})
  console.log('LARGE_PROJECT_BROWSER',JSON.stringify({works:ready.works,chaptersPerWork,screenplays:ready.scripts,proseBytes:ready.proseBytes,
    appOpenMs:openMs,reopenMs,saveShortcutMs:saveMs,searchMs,structureMs,historyMs,inputToFrame:elapsed(latencies),appCpuMs,
    inputDriverRoundtrip:elapsed(acknowledgements),initialHeap,finalHeap,native:samples.filter(x=>['open_recent','save_document','history_list','structure_edit','save_screenplay'].includes(x.command))}))
  assert.ok(commands.includes('save_document') && commands.includes('structure_edit') && commands.includes('save_screenplay'))
},{testName:'large_project_tests::chromium_transport',timeoutMs:30000})
