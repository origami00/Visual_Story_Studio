// Synthetic project/picker; review, grants, saves and reopen use real Rust services.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {runStudio} from './studio-native.mjs'
await runStudio(async({page,open,request,commands})=>{
 const button=name=>page.getByRole('button',{name,exact:true}),prose=page.locator('textarea.prose'),dialog=page.getByRole('dialog',{name:'扩展',exact:true})
 const projectId=(await request('list_projects',{})).value[0].id
 const call=async(command,args={})=>{const r=await request(command,{projectId,...args});assert.ok(!r.error,JSON.stringify(r));return r.value}
 const primary=(await call('refresh_project')).works[0],second=await call('test_search_second_document',{workId:primary.id})
 const menu=async name=>{await button('文稿').click();await page.getByRole('menuitem',{name,exact:true}).click()}
 const run=async()=>{await dialog.getByRole('button',{name:'运行预览',exact:true}).click();await dialog.getByText('建议 · 核对渡轮术语',{exact:true}).waitFor()}
 const term=()=>dialog.locator('[data-extension-finding]').filter({hasText:'建议 · 核对渡轮术语'})
 const locate=()=>term().getByRole('button',{name:'定位到正文',exact:true})
 const grant=async()=>{await dialog.getByRole('button',{name:'启用',exact:true}).click();assert.equal(await dialog.getByRole('button',{name:'授权并启用',exact:true}).isDisabled(),true);await dialog.getByLabel('允许此版本读取当前已保存的单个章节').check();await dialog.getByRole('button',{name:'授权并启用',exact:true}).click();await dialog.getByText('已启用扩展。',{exact:true}).waitFor()}
 const selected=async text=>{await dialog.waitFor({state:'detached'});await page.waitForFunction(({chapter,text})=>{const a=document.querySelector('textarea.prose');return a?.dataset.document===chapter&&document.activeElement===a&&a.value.slice(a.selectionStart,a.selectionEnd)===text},{chapter:second.chapterId,text})}
 await open();await menu('小说文稿 · 检索副稿');await page.waitForFunction(id=>document.querySelector('textarea.prose')?.dataset.document===id,second.chapterId)
 const body='𠮷副稿本章秘词。\ne\u0301搭乘星际渡轮，再换渡船。（未闭合\n待补。'
 await prose.fill(body);await menu('本章扩展');await dialog.getByRole('button',{name:'选择扩展声明',exact:true}).click();await dialog.getByRole('button',{name:'确认安装',exact:true}).click();await dialog.getByText('已安装。启用时需要确认读取权限。',{exact:true}).waitFor()
 assert.ok(commands.includes('save_document'),'opening review flushes the real secondary document')
 assert.equal(await dialog.getByRole('button',{name:'运行预览',exact:true}).isDisabled(),true);await grant();await run()
 assert.equal(await term().count(),1,'preferred longest form masks its inner alias');assert.equal(await dialog.locator('[data-extension-finding]').count(),3,'one alias, one unclosed mark and one legacy literal')
 const beforeLocate=(await call('review_fixture_stats')).reads
 await locate().click();await selected('渡船');assert.equal(await prose.inputValue(),body)
 assert.equal((await call('review_fixture_stats')).reads-beforeLocate,2,'only the two host-gated native rechecks read the chapter')
 assert.deepEqual((await call('refresh_project')).works.find(w=>w.documentId===primary.documentId).chapters,primary.chapters)
 console.log('Passed exact secondary-document UTF-16 selection, preferred-term suppression, paired marks and legacy mixed rules without edits')

 // Start composition in the actual active, writable editor. A modal makes the
 // background textarea inert; sending it compositionstart after showModal()
 // would correctly be rejected as an inactive linked view, not author input.
 assert.equal(await prose.evaluate(a=>document.activeElement===a&&!a.readOnly&&!a.closest('[inert]')),true)
 await prose.dispatchEvent('compositionstart');const beforeIme=(await call('review_fixture_stats')).reads
 await button('文稿').click({force:true})
 assert.equal(await page.getByRole('menu',{name:'文稿',exact:true}).count(),0,'IME capture blocks the author entry point')
 assert.equal(await dialog.count(),0)
 assert.equal((await call('review_fixture_stats')).reads,beforeIme,'IME capture blocks before another chapter read')
 await prose.dispatchEvent('compositionend');await menu('本章扩展');await run();await locate().click();await selected('渡船')
 await menu('本章扩展');await run();let fresh=(await call('refresh_project')).works.find(w=>w.documentId===second.documentId)
 const revised=body+'\n作者在另一写入中保存。'
 await call('save_document',{request:{projectId,documentId:second.documentId,chapterId:second.chapterId,expectedRevision:fresh.revision,text:revised,commandId:randomUUID()}})
 await locate().click();await dialog.getByRole('alert').filter({hasText:'章节或保存版本已变化'}).waitFor();assert.equal(await dialog.count(),1);await dialog.getByRole('button',{name:'关闭',exact:true}).click();await open();assert.equal(await prose.inputValue(),revised)
 await menu('本章扩展');await run();const beforeRevoke=(await call('review_fixture_stats')).reads;await call('review_fixture_revoke');await locate().click();await dialog.getByRole('alert').filter({hasText:'扩展列表已变化'}).waitFor();assert.equal((await call('review_fixture_stats')).reads,beforeRevoke,'revoked grant rejects before the saved-chapter reader')
 await dialog.getByRole('button',{name:'刷新列表',exact:true}).click();await dialog.getByRole('button',{name:'启用',exact:true}).waitFor();assert.equal(await dialog.getByRole('button',{name:'运行预览',exact:true}).isDisabled(),true)
 console.log('Passed browser composition barrier, external save rejection and native revocation before any source read')

 await grant();await run();await dialog.getByRole('button',{name:'选择扩展声明',exact:true}).click();await dialog.getByRole('heading',{name:'安装扩展',exact:true}).waitFor();assert.equal(await locate().isDisabled(),true,'pending installation cannot be bypassed by an old finding')
 await dialog.getByRole('button',{name:'确认安装',exact:true}).click();await dialog.getByText('已安装。启用时需要确认读取权限。',{exact:true}).waitFor();assert.equal(await dialog.getByRole('button',{name:'运行预览',exact:true}).isDisabled(),true)
 let stats=await call('review_fixture_stats');assert.equal(stats.registry.entries[0].manifest.version,'1.1.0');assert.equal(stats.registry.entries[0].enabled,false)
 await grant();await run();await dialog.getByRole('button',{name:'关闭',exact:true}).click();await open();assert.equal(await prose.inputValue(),revised)
 await menu('本章扩展');await run();await locate().click();await selected('渡船');stats=await call('review_fixture_stats');assert.equal(stats.registry.entries[0].manifest.version,'1.1.0');assert.equal(stats.registry.entries[0].enabled,true)
 fresh=(await call('refresh_project')).works.find(w=>w.documentId===second.documentId);assert.equal(fresh.chapters[0].text.replace(/\r\n|\r/g,'\n'),revised)
 assert.deepEqual((await call('refresh_project')).works.find(w=>w.documentId===primary.documentId).chapters,primary.chapters)
 const storage=await page.evaluate(()=>JSON.stringify([localStorage,sessionStorage]));assert.ok(!storage.includes('副稿本章秘词')&&!storage.includes('另一写入中保存'))
 console.log('Passed exact-version reconsent, persisted grants and SQLite reopen; source prose remains unchanged by review and locating')
},{testName:'extensions::tests::review_ui::studio_transport',startupTimeoutMs:900000,timeoutMs:30000,expectedError:(command,error)=>command==='extension_preview'&&['EXTENSION_DOCUMENT_CHANGED','EXTENSION_CONFLICT'].includes(error)})
