// Synthetic Studio UI over the native fixture; fault injection only drops/denies
// the transport response. No browser value assignment writes the prose body.
import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'
import {desktopSchema} from './development-lineage.mjs'
await runStudio(async({page,open,commands,schema})=>{
 assert.equal(schema,desktopSchema)
 await page.context().grantPermissions(['clipboard-read','clipboard-write'])
 const button=name=>page.getByRole('button',{name,exact:true})
 const prose=()=>page.locator('textarea.prose')
 const dialog=()=>page.getByRole('dialog',{name:'提示任务',exact:true})
 const menu=async(title,item)=>{await button(title).click();await page.getByRole('menuitem',{name:item,exact:true}).click()}
 const show=async(mode='review')=>{await menu(mode==='create'?'文稿':'视图',mode==='create'?'生成提示任务':'提示任务记录');await dialog().waitFor()}
 const close=async()=>{await button('关闭提示任务').click();await dialog().waitFor({state:'detached'})}
 const quote='灯塔🌊，夜色尚未退去。'
 const body='🌊甲\r\n'+quote+'\n尾声里仍有灯塔。'
 const complete='请核对叙事视角与时间顺序。\n\n作者完整提示：'+quote+'\n保留现有事实，只给建议。'
 const choose=async()=>{await prose().evaluate((field,quote)=>{const from=field.value.indexOf(quote);field.focus();field.setSelectionRange(from,from+quote.length)},quote)}
 await prose().fill(body)
 await choose()
 // The protected source opener must refuse an active composition.
 await prose().dispatchEvent('compositionstart',{data:'灯'})
 await button('文稿').click()
 assert.equal(await button('文稿').getAttribute('aria-expanded'),'false')
 assert.equal(await dialog().count(),0)
 await prose().dispatchEvent('compositionend',{data:'灯'})
 await choose();await show('create')
 assert.ok(commands.indexOf('save_document')<commands.indexOf('prompt_task_directory'))
 await page.getByLabel('任务类型',{exact:true}).fill('视角检查')
 await page.getByLabel('完整提示词',{exact:true}).fill(complete)
 await page.getByLabel('完整提示词',{exact:true}).dispatchEvent('compositionstart',{data:'词'})
 await button('保存并冻结').click()
 assert.equal(commands.filter(command=>command==='create_prompt_task').length,0,'IME cannot freeze an unfinished authored prompt')
 await page.getByLabel('完整提示词',{exact:true}).press('Escape')
 assert.equal(await page.getByRole('alertdialog',{name:'草稿尚未保存'}).count(),0)
 await page.getByLabel('完整提示词',{exact:true}).dispatchEvent('compositionend',{data:'词'})
 // A native close cannot retire the unsaved authored task.
 await page.evaluate(()=>window.synthetic.close())
 await dialog().getByText('请先完成当前操作或关闭对话框，再退出。',{exact:true}).waitFor()
 assert.equal(await page.evaluate(()=>window.synthetic.closed),false)
 await page.getByLabel('完整提示词',{exact:true}).press('Escape')
 await page.getByRole('alertdialog',{name:'草稿尚未保存'}).waitFor()
 await page.keyboard.press('ControlOrMeta+s')
 assert.equal(commands.filter(command=>command==='create_prompt_task').length,0,'discard confirmation cannot save through the dialog shortcut')
 assert.equal(await page.getByRole('alertdialog',{name:'草稿尚未保存'}).count(),1)
 await button('继续编辑').click()
 assert.equal(await page.getByLabel('完整提示词',{exact:true}).inputValue(),complete)
 // Use a test-only outer transport wrapper. The actual successful command
 // still reaches Rust/SQLite; one saved reply is deliberately lost afterwards.
 await page.evaluate(()=>{
  const original=window.__TAURI_INTERNALS__.invoke
  window.promptProof={mode:'reject',requests:[],replies:[],holdDirectory:true}
  window.__TAURI_INTERNALS__.invoke=async(command,args)=>{
   if(command==='prompt_task_directory'&&window.promptProof.holdDirectory){window.promptProof.holdDirectory=false;const snapshot=await original(command,args);return new Promise(resolve=>{window.releasePromptDirectory=()=>resolve(snapshot);window.promptProof.directoryWaiting=true}).then(value=>{window.promptProof.directoryReleased=true;return value})}
   if(command!=='create_prompt_task')return original(command,args)
   window.promptProof.requests.push(JSON.parse(JSON.stringify(args.request)))
   if(window.promptProof.mode==='reject'){window.promptProof.mode='drop';throw 'PROMPT_TASK_INVALID'}
   const result=await original(command,args);window.promptProof.replies.push(result)
   if(window.promptProof.mode==='drop'){window.promptProof.mode='normal';throw 'MIGRATION_COMMIT_UNKNOWN'}
   return result
  }
 })
 await button('刷新记录').click()
 await page.waitForFunction(()=>window.promptProof.directoryWaiting)
 await button('保存并冻结').click()
 await dialog().getByRole('alert').filter({hasText:'任务类型或提示词'}).waitFor()
 assert.equal(await page.getByLabel('完整提示词',{exact:true}).inputValue(),complete)
 await button('保存并冻结').click()
 await button('核对并重试保存').waitFor()
 assert.equal(await page.getByLabel('完整提示词',{exact:true}).getAttribute('readonly'),'')
 assert.equal(await page.getByLabel('完整提示词',{exact:true}).inputValue(),complete)
 await button('核对并重试保存').click()
 await page.getByLabel('已冻结的完整提示词',{exact:true}).waitFor()
 assert.equal(await page.getByLabel('已冻结的完整提示词',{exact:true}).inputValue(),complete)
 await page.evaluate(()=>window.releasePromptDirectory())
 await page.waitForFunction(()=>window.promptProof.directoryReleased)
 await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
 assert.equal(await dialog().locator('aside li').count(),1,'a late pre-save directory cannot replace the committed row')
 assert.equal(await dialog().getByText('正在读取提示任务…',{exact:true}).count(),0)
 const proof=await page.evaluate(()=>window.promptProof)
 assert.equal(proof.requests.length,3);assert.deepEqual(proof.requests[0],proof.requests[1]);assert.deepEqual(proof.requests[1],proof.requests[2])
 assert.equal(proof.replies.length,2);assert.equal(proof.replies[1].replayed,true)
 assert.equal(proof.replies[1].id,proof.replies[0].id)
 assert.equal(proof.replies[1].directory.tasks.length,1)
 assert.equal(proof.replies[1].directory.tasks[0].selectedText,quote)
 await button('复制完整提示词').click()
 assert.equal(await page.evaluate(()=>navigator.clipboard.readText()),complete)
 await button('定位原选区').click();await dialog().waitFor({state:'detached'})
 await page.waitForFunction(quote=>{const area=document.querySelector('textarea.prose');return area&&document.activeElement===area&&area.value.slice(area.selectionStart,area.selectionEnd)===quote},quote)
 assert.equal(await prose().inputValue(),body.replace(/\r\n?/g,'\n'))
 const origin=await page.getByLabel('当前作品',{exact:true}).inputValue()
 // The task is scoped to its actual document/work; another active work has no row.
 const other=await page.getByLabel('当前作品',{exact:true}).locator('option').evaluateAll((options,origin)=>options.map(option=>option.value).find(value=>value!==origin),origin)
 assert.ok(other,'the two-work native fixture is required')
 await page.getByLabel('当前作品',{exact:true}).selectOption(other)
 await show();await dialog().getByText('当前文稿还没有提示任务。',{exact:true}).waitFor();await close()
 await page.getByLabel('当前作品',{exact:true}).selectOption(origin)
 await page.waitForFunction(body=>document.querySelector('textarea.prose')?.value===body,body.replace(/\r\n?/g,'\n'))
 await open() // Native fixture drops/reopens the same SQLite file.
 await show()
 await dialog().getByRole('button').filter({hasText:'视角检查'}).click()
 assert.equal(await page.getByLabel('已冻结的完整提示词',{exact:true}).inputValue(),complete)
 assert.equal(await page.getByLabel('已冻结的完整提示词',{exact:true}).getAttribute('readonly'),'')
 await close()
 await prose().fill('源文已经更新。\n'+quote+'\n不同的后续内容。')
 await show()
 await dialog().getByRole('button').filter({hasText:'视角检查'}).click()
 await dialog().getByText('源文已改变',{exact:true}).first().waitFor()
 assert.equal(await button('定位原选区').isDisabled(),true)
 assert.equal(await page.getByLabel('已冻结的完整提示词',{exact:true}).inputValue(),complete)
 await button('复制完整提示词').click()
 assert.equal(await page.evaluate(()=>navigator.clipboard.readText()),complete)
 await page.screenshot({path:'/tmp/vss-prompt-task-studio.png'})
 await close()
 // Review remains available even when the current selection cannot become a task.
 for(const selection of ['灯'.repeat(20_001),' \t\n']){
  await prose().fill(selection);await prose().press('ControlOrMeta+A')
  await show();await dialog().getByRole('button').filter({hasText:'视角检查'}).click()
  assert.equal(await page.getByLabel('已冻结的完整提示词',{exact:true}).inputValue(),complete)
  assert.equal(await button('从本次选区新建').isDisabled(),true);await close()
 }
 const storage=await page.evaluate(()=>JSON.stringify([localStorage,sessionStorage]))
 assert.ok(!storage.includes(complete)&&!storage.includes(quote),'no authored prompt/body in browser persistence')
 await page.evaluate(()=>window.synthetic.close());await page.waitForFunction(()=>window.synthetic.closed)
 console.log('PASS prompt selection/IME/save barrier, draft close protection, real unknown-receipt replay, frozen text/copy, exact locate, two-work isolation, SQLite reopen and changed-source review')
},{testName:'timelines::proof_tests::chromium_transport',startupTimeoutMs:900000,timeoutMs:30000})
