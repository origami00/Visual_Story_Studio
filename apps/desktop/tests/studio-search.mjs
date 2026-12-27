import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'
import {desktopSchema} from './development-lineage.mjs'
let faulty=false,hold=false,held,release,heldReady,cancelledSnapshot
const waiting=()=>new Promise(resolve=>{heldReady=resolve})
await runStudio(async({page,open,commands,request,schema})=>{
 assert.equal(schema,desktopSchema)
 const [{id:projectId}]=(await request('list_projects',{})).value
 const response=await request('test_search_seed',{projectId});assert.ok(!response.error,JSON.stringify(response));const ids=response.value
 const control=async(command,args={})=>{const reply=await request(command,{projectId,...args});assert.ok(!reply.error,JSON.stringify(reply));return reply.value}
 const button=name=>page.getByRole('button',{name,exact:true})
 const menu=async(name)=>{await button('视图').click();await page.getByRole('menuitem',{name,exact:true}).click()}
 const show=async(mode='项目搜索与引用')=>{await menu(mode);await page.getByRole('dialog',{name:mode,exact:true}).waitFor();await button('搜索').waitFor({state:'visible'});await page.waitForFunction(()=>!Array.from(document.querySelectorAll('button')).find(b=>b.textContent==='搜索')?.disabled)}
 const close=async()=>{await button('关闭搜索').click();await page.getByRole('dialog',{name:/项目搜索与引用|跨作品与世界关系检索/}).waitFor({state:'detached'})}
 const find=async(text,kind='')=>{await page.getByLabel('查找文字',{exact:true}).fill(text);await page.getByLabel('类型',{exact:true}).selectOption(kind);await button('搜索').click();await page.getByRole('list',{name:'搜索结果'}).waitFor()}
 const preview=async(text)=>{await page.getByRole('list',{name:'搜索结果'}).getByRole('button').filter({hasText:text}).first().click();await page.getByRole('complementary',{name:'命中上下文与引用'}).waitFor()}
 const selected=async(text)=>{await page.waitForFunction(text=>{const f=document.querySelector('textarea.prose');return f&&f.value.slice(f.selectionStart,f.selectionEnd)===text&&document.activeElement===f},text)}
 const prose=page.locator('textarea.prose')
 const source='🌊原文\r\n这里是源文稿的合成灯塔。\n尾声还在。'
 await control('test_search_fault',{enabled:true});faulty=true;await prose.fill(source)
 const before=commands.filter(c=>c==='project_search_catalog').length;await menu('项目搜索与引用');await page.getByRole('alert').first().waitFor();assert.equal(await page.locator('dialog.studio-search-dialog').count(),0);assert.equal(commands.filter(c=>c==='project_search_catalog').length,before);assert.equal(await prose.inputValue(),source.replace(/\r\n?/g,'\n'))
 await control('test_search_fault',{enabled:false});faulty=false;await show();assert.ok(commands.indexOf('save_document')<commands.indexOf('project_search_catalog'))
 await find('合成检索灯塔','text');await preview('正文 ·');await control('test_search_change',{documentId:ids.targetDocumentId});await button('打开准确命中').click();await page.getByRole('alert').filter({hasText:'内容已变化'}).waitFor();assert.equal(await prose.inputValue(),source.replace(/\r\n?/g,'\n'))
 await find('合成检索灯塔','text');await preview('正文 ·');await button('打开准确命中').click();await selected('合成检索灯塔');assert.equal(await prose.inputValue(),'🌊新的开头。\n合成检索灯塔已经变化。')
 await menu('返回搜索前文档');await page.waitForFunction(text=>document.querySelector('textarea.prose')?.value===text,source.replace(/\r\n?/g,'\n'))
 await open();assert.equal(await prose.inputValue(),source.replace(/\r\n?/g,'\n'))
 // This lookup returns exactly one of two same-name characters, and the native ID selects the right card.
 const entity=async(text,kind,id,mode='项目搜索与引用',result)=>{await show(mode);await find(text,kind);await preview(result??({character:'人物 ·',loreEntity:'设定 ·',world:'世界 ·',storyEvent:'事件 ·',timeline:'时间线 ·',settingRule:'设定规则 ·',work:'作品 ·'}[kind]));if(mode!=='项目搜索与引用')await page.screenshot({path:'/tmp/vss-studio-search-21-29.png'});await button(mode==='项目搜索与引用'?'打开准确命中':'打开关系目标').click();await page.waitForFunction(({kind,id})=>Array.from(document.querySelectorAll('[data-search-located]')).some(e=>e.closest('[data-entity-id]')?.getAttribute('data-entity-id')===id&&e.closest('[data-entity-kind]')?.getAttribute('data-entity-kind')===kind),{kind,id});if(mode==='项目搜索与引用')assert.equal(await page.evaluate(()=>window.getSelection()?.toString()),text)}
 const back=async()=>{await page.locator('dialog.story-panel').press('Escape');await page.locator('dialog.story-panel').waitFor({state:'detached'})}
 await entity('人物精确定位片段','character',ids.characterId);await back()
 await entity('属性定位片段','loreEntity',ids.loreId,'项目搜索与引用','设定 · 检索设定源');await back()
 await entity('规则精确定位片段','settingRule',ids.ruleId);await back()
 await entity('事件精确定位片段','storyEvent',ids.eventId);await back()
 await entity('时间线精确定位片段','timeline',ids.timelineId);await back()
 await entity('检索设定源','world',ids.otherWorldId,'跨作品与世界关系检索','世界 · 检索平行世界');await back()
 await entity('在目标作品中出现','character',ids.characterId);await back()
 await entity('检索别名','work',ids.targetWorkId,'跨作品与世界关系检索','作品 · 检索目标作品');await menu('返回搜索前文档');await prose.waitFor()
 console.log('PASS literal entity IDs and semantic cross-work/cross-world navigation')
 // Late reply must neither restore cancelled results nor keep the old snapshot alive.
 await show();hold=true;held=waiting();await page.getByLabel('查找文字',{exact:true}).fill('检索');await button('搜索').click();await held;await button('取消并释放').click();release();hold=false;await page.getByText('搜索已取消，结果已释放。',{exact:true}).waitFor();assert.equal(await page.getByRole('list',{name:'搜索结果'}).count(),0);assert.match(cancelledSnapshot,/^[0-9a-f-]{36}$/);assert.ok((await request('project_search_page',{request:{projectId,snapshotId:cancelledSnapshot,offset:0}})).error);await close()
 console.log('PASS cancellation ignores the late response and removes the native snapshot')
 // Hidden sections are not opened, even when a previously captured hit names their item.
 await show();await find('合成检索灯塔','text');await preview('正文 ·');await control('test_search_hide',{documentId:ids.targetDocumentId,chapterId:ids.targetChapterId,enabled:true});await button('打开准确命中').click();await page.getByRole('alert').filter({hasText:/目标已删除、归档|内容已变化/}).waitFor();assert.equal(await prose.inputValue(),source.replace(/\r\n?/g,'\n'));await close();await show();await page.getByLabel('查找文字',{exact:true}).fill('合成检索灯塔');await page.getByLabel('类型',{exact:true}).selectOption('text');await button('搜索').click();await page.getByRole('status').filter({hasText:'没有找到匹配文字'}).waitFor();assert.equal(await page.getByRole('list',{name:'搜索结果'}).getByRole('button').count(),0);await close();await control('test_search_hide',{documentId:ids.targetDocumentId,chapterId:ids.targetChapterId,enabled:false})
 console.log('PASS hidden chapter rejects the cached hit and produces zero fresh text hits')
 // The two documents share the same title. Select by work, then verify the
 // actual catalog document and its text, without falling back to the source.
 await show()
 await find('正文','document')
 const named=page.getByRole('list',{name:'搜索结果'}).getByRole('button').filter({hasText:'文档 · 正文'})
 assert.equal(await named.count(),2)
 await named.filter({hasText:'检索目标作品'}).click()
 await button('打开准确命中').click()
 const title=page.locator('[data-entity-kind="document"][data-search-field="title"]:focus')
 await title.waitFor()
 assert.equal(await title.getAttribute('data-entity-id'),ids.targetDocumentId)
 assert.equal(await page.evaluate(()=>window.getSelection()?.toString()),'正文')
 assert.equal(await prose.getAttribute('data-document'),ids.targetChapterId)
 await menu('返回搜索前文档')
 await page.waitForFunction(text=>document.querySelector('textarea.prose')?.value===text,source.replace(/\r\n?/g,'\n'))
 // A cached hit cannot navigate after its work is archived.
 await show();await find('合成检索灯塔','text');await preview('正文 ·');await control('test_search_archive',{workId:ids.targetWorkId});await button('打开准确命中').click();await page.getByRole('alert').filter({hasText:/目标已删除、归档|内容已变化/}).waitFor();assert.equal(await prose.inputValue(),source.replace(/\r\n?/g,'\n'));await close()
 await open();assert.equal(await prose.inputValue(),source.replace(/\r\n?/g,'\n'))
 await page.evaluate(()=>window.synthetic.close());await page.waitForFunction(()=>window.synthetic.closed)
 console.log('PASS Studio → Rust/SQLite: save barrier, cross-document exact selection/reopen, same-name entities, lore attributes/rules/events/timelines, 2-hop worlds, stale/archive guards and late cancel')
},{startupTimeoutMs:900000,timeoutMs:30000,expectedError:(cmd,error)=>faulty&&['stage_checkpoint','save_document','check_document_save'].includes(cmd)||['SEARCH_STALE','SEARCH_TARGET_UNAVAILABLE','SEARCH_CANCELLED'].includes(error),afterReply:async(cmd,data)=>{if(cmd==='project_search'&&hold){hold=false;cancelledSnapshot=data.value?.snapshotId;heldReady();await new Promise(resolve=>{release=resolve})}}})
