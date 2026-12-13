import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'
import {desktopSchema} from './development-lineage.mjs'
await runStudio(async({page,open,schema,commands})=>{
 assert.equal(schema,desktopSchema)
 await page.setViewportSize({width:1580,height:940})
 const button=name=>page.getByRole('button',{name,exact:true})
 const main=()=>page.getByRole('textbox',{name:'正文',exact:true})
 const linked=()=>page.getByRole('textbox',{name:'联动正文',exact:true})
 const menu=async(title,item)=>{await button(title).click();await page.getByRole('menuitem',{name:item,exact:true}).click()}
 const settle=async()=>page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
 const installProof=async()=>page.evaluate(()=>{
  const invoke=window.__TAURI_INTERNALS__.invoke
  window.linkedProof={saves:[],results:[],failures:[]}
  window.__TAURI_INTERNALS__.invoke=async(command,args)=>{
   if(command==='save_document')window.linkedProof.saves.push(structuredClone(args.request))
   try{const result=await invoke(command,args);if(command==='save_document')window.linkedProof.results.push({request:structuredClone(args.request),revision:result});return result}
   catch(error){window.linkedProof.failures.push({command,error:String(error)});throw error}
  }
 })
 await installProof()
 const text=Array.from({length:220},(_,i)=>`第${i+1}段　灯塔🌊照着海面，记下独立位置。`).join('\n\n')
 await main().fill(text);await main().press('ControlOrMeta+s')
 await page.waitForFunction(()=>window.linkedProof.results.length>0)
 await page.locator('[data-kind=script] .desk-label').click()
 await page.getByRole('menuitem',{name:'左右拆分',exact:true}).click()
 await button('联动编辑当前章节').click();await linked().waitFor()
 assert.equal(await linked().inputValue(),text)
 // Only the focused view delegates changes; the shared Writer still saves once.
 await linked().click();await linked().press('ControlOrMeta+End');await linked().press('Enter');await linked().pressSequentially('联动补写🌙')
 const first=await linked().inputValue();await page.waitForFunction(text=>document.querySelector('textarea[aria-label="正文"]')?.value===text,first)
 await main().click();await main().press('ControlOrMeta+End');await main().press('Enter');await main().pressSequentially('主视图续写')
 const second=await main().inputValue();assert.ok(second.endsWith('主视图续写'));await settle();assert.equal(await linked().inputValue(),second)
 // Both views use one undo/redo sequence, never their independent native histories.
 await linked().click();await linked().press('ControlOrMeta+z');await settle()
 const undone=await linked().inputValue();assert.notEqual(undone,second);assert.equal(await main().inputValue(),undone)
 await linked().press('ControlOrMeta+y');await page.waitForFunction(text=>document.querySelector('textarea[aria-label="正文"]')?.value===text,second)
 // Each view keeps a separate selection and scroll position across the other's edit.
 await main().evaluate(area=>{area.focus();area.setSelectionRange(100,110);area.scrollTop=900;area.dispatchEvent(new Event('select'));area.dispatchEvent(new Event('scroll'))})
 await linked().evaluate(area=>{area.focus();area.setSelectionRange(area.value.length,area.value.length);area.scrollTop=2100;area.dispatchEvent(new Event('select'));area.dispatchEvent(new Event('scroll'))})
 await linked().pressSequentially('再次补写');await settle()
 const position=await main().evaluate(area=>({start:area.selectionStart,end:area.selectionEnd,top:area.scrollTop}))
 assert.deepEqual([position.start,position.end],[100,110]);assert.ok(Math.abs(position.top-900)<2)
 assert.ok((await linked().evaluate(area=>area.scrollTop))>1000)
 // IME owns the active textarea through blur and rejects another view's focus.
 const savesBefore=await page.evaluate(()=>window.linkedProof.saves.length)
 await linked().dispatchEvent('compositionstart',{data:'潮'})
 await main().click();assert.equal(await linked().evaluate(area=>document.activeElement===area),true)
 await linked().press('ControlOrMeta+s');await page.evaluate(()=>window.synthetic.close())
 assert.equal(await page.evaluate(()=>window.synthetic.closed),false)
 assert.equal(await page.evaluate(()=>window.linkedProof.saves.length),savesBefore)
 await linked().dispatchEvent('compositionend',{data:'潮'})
 // Find and frozen prompt selection must refer to the active linked source.
 await linked().evaluate(area=>{const from=area.value.indexOf('灯塔🌊');area.focus();area.setSelectionRange(from,from+'灯塔🌊'.length)})
 await linked().press('ControlOrMeta+f')
 const find=page.getByRole('textbox',{name:'查找正文',exact:true})
 await find.waitFor();assert.equal(await find.inputValue(),'灯塔🌊');await find.press('Escape');await linked().waitFor()
 await linked().evaluate(area=>{const from=area.value.indexOf('灯塔🌊');area.focus();area.setSelectionRange(from,from+'灯塔🌊'.length)})
 await menu('文稿','生成提示任务')
 const prompt=page.getByRole('dialog',{name:'提示任务',exact:true});await prompt.waitFor()
 await prompt.getByLabel('任务类型',{exact:true}).fill('双视图来源核对')
 await prompt.getByRole('button',{name:'保存并冻结',exact:true}).click()
 await prompt.getByLabel('已冻结的完整提示词',{exact:true}).waitFor()
 await prompt.getByRole('button',{name:'定位原选区',exact:true}).click();await prompt.waitFor({state:'detached'});await settle()
 assert.deepEqual(await page.locator('textarea.prose').evaluateAll(areas=>areas.filter(area=>document.activeElement===area).map(area=>area.value.slice(area.selectionStart,area.selectionEnd))),['灯塔🌊'])
 await button('专注当前视图').click();await settle();assert.equal(await linked().isVisible(),true);assert.equal(await main().isVisible(),false)
 await button('退出专注').click();await settle()
 // A narrow projection keeps the focused editor reachable without changing the stored layout.
 await linked().click();await page.setViewportSize({width:670,height:650});await settle()
 assert.equal(await linked().isVisible(),true);assert.equal(await main().isVisible(),false)
 const local=await linked().inputValue();await linked().press('ControlOrMeta+End');await linked().pressSequentially('窄屏补写');await settle()
 assert.equal(await linked().inputValue(),local+'窄屏补写')
 await page.setViewportSize({width:1580,height:940});await settle();assert.equal(await main().inputValue(),await linked().inputValue())
 // A real chapter command retires both old DOM generations; the linked view follows only the new source.
 const firstChapterText=await main().inputValue(),retiredChapter=await linked().elementHandle()
 await button('新建章节').click();await page.getByLabel('章节名称',{exact:true}).fill('联动第二章');await page.getByLabel('章节名称',{exact:true}).press('Enter')
 await page.waitForFunction(()=>document.querySelector('textarea[aria-label="正文"]')?.value==='')
 assert.equal(await retiredChapter.evaluate(area=>area.isConnected),false)
 await retiredChapter.evaluate(area=>area.dispatchEvent(new InputEvent('input',{bubbles:true,data:'旧章事件'})))
 await linked().click();await linked().pressSequentially('只属于第二章的文字🌊')
 const secondChapter=await linked().getAttribute('data-document'),secondChapterText=await linked().inputValue()
 await linked().press('ControlOrMeta+s');await page.waitForFunction(id=>window.linkedProof.results.at(-1)?.request.chapterId===id,secondChapter)
 await button('第一章').click();await page.waitForFunction(text=>document.querySelector('textarea[aria-label="正文"]')?.value===text,firstChapterText)
 assert.equal(await linked().inputValue(),firstChapterText)
 // Removing the editable view transfers the alias, preserving the sole dirty session.
 await page.locator('[data-kind=preview] .desk-label').click();await page.getByRole('menuitem',{name:'关闭区域',exact:true}).click()
 await button('确认关闭').click();await linked().waitFor({state:'detached'})
 const retained=await main().inputValue();assert.ok(retained.endsWith('窄屏补写'))
 await main().click();await main().press('ControlOrMeta+s');await page.waitForFunction(text=>window.linkedProof.results.at(-1)?.request.text===text,retained)
 const origin=await page.getByLabel('当前作品',{exact:true}).inputValue()
 // Switching documents drops runtime link mode and prevents late detached input.
 await page.locator('[data-kind=script] .desk-label').click();await page.getByRole('menuitem',{name:'左右拆分',exact:true}).click();await button('联动编辑当前章节').click();await linked().click()
 const old=await linked().elementHandle()
 const other=await page.getByLabel('当前作品',{exact:true}).locator('option').evaluateAll((options,origin)=>options.map(option=>option.value).find(value=>value!==origin),origin)
 assert.ok(other);await page.getByLabel('当前作品',{exact:true}).selectOption(other);await linked().waitFor({state:'detached'})
 assert.equal(await old.evaluate(area=>area.isConnected),false);await old.evaluate(area=>area.dispatchEvent(new InputEvent('input',{bubbles:true,data:'旧视图事件'})))
 await page.getByLabel('当前作品',{exact:true}).selectOption(origin);await page.waitForFunction(text=>document.querySelector('textarea[aria-label="正文"]')?.value===text,retained)
 await open();await main().waitFor();assert.equal(await main().inputValue(),retained);await installProof()
 // Another genuine native commit advances SQLite while this one Writer retains its old revision.
 await button('联动编辑当前章节').click();await linked().click()
 const external='磁盘上的较新正文。灯塔🌊仍在。'
 await page.evaluate(async text=>{const api=window.__TAURI_INTERNALS__.invoke;const p=await api('list_projects',{});const project=await api('refresh_project',{projectId:p[0].id});const documentId=document.querySelector('select[aria-label="当前作品"]').value;const work=project.works.find(w=>w.documentId===documentId);const chapter=work.chapters.find(c=>!c.archived);window.externalProof={request:{projectId:project.id,documentId,chapterId:chapter.id,expectedRevision:work.revision,text,commandId:crypto.randomUUID()}};window.externalProof.revision=await api('save_document',{request:window.externalProof.request})},external)
 const unsaved='旧修订上的待处理草稿🌙'
 await linked().fill(unsaved);await linked().press('ControlOrMeta+s')
 await page.locator('.save-alert').filter({hasText:'磁盘上的版本已变化'}).waitFor()
 assert.equal(await main().inputValue(),unsaved);assert.equal(await linked().inputValue(),unsaved)
 await page.evaluate(()=>window.synthetic.close());await page.getByRole('dialog',{name:'正文还没有保存',exact:true}).waitFor()
 assert.equal(await page.evaluate(()=>window.synthetic.closed),false);await button('继续编辑').click()
 assert.equal(await linked().inputValue(),unsaved)
 const proof=await page.evaluate(async()=>{const api=window.__TAURI_INTERNALS__.invoke,p=await api('list_projects',{}),project=await api('refresh_project',{projectId:p[0].id});return {project,external:window.externalProof,failures:window.linkedProof.failures}})
 const actual=proof.project.works.find(w=>w.documentId===proof.external.request.documentId)
 assert.equal(actual.chapters.find(c=>c.id===secondChapter).text,secondChapterText)
 assert.equal(actual.revision,proof.external.revision);assert.equal(actual.chapters.find(c=>c.id===proof.external.request.chapterId).text,external)
 assert.ok(proof.failures.some(x=>x.command==='save_document'&&x.error==='REVISION_CONFLICT'))
 const storage=await page.evaluate(()=>JSON.stringify([localStorage,sessionStorage]))
 assert.ok(!storage.includes(unsaved)&&!storage.includes(retained),'layout/preferences never persist manuscript text')
 await page.screenshot({path:'/tmp/vss-linked-view-studio.png'})
 await page.evaluate(()=>window.synthetic.close());await page.getByRole('dialog',{name:'正文还没有保存',exact:true}).waitFor();await button('放弃修改…').click();await button('确认放弃并关闭').click();await page.waitForFunction(()=>window.synthetic.closed)
 await open();assert.equal(await main().inputValue(),external)
 console.log('PASS linked views share Writer/native save and undo, independent selection/scroll, IME owner, find/prompt identity, narrow projection/removal, document switch/reopen and genuine SQLite revision conflict preserving the shared draft')
},{testName:'timelines::proof_tests::chromium_transport',startupTimeoutMs:900000,timeoutMs:30000,expectedError:(command,error)=>['save_document','stage_checkpoint'].includes(command)&&error==='REVISION_CONFLICT'})
