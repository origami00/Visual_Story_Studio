import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

await runStudio(async({page,open,request,commands})=>{
  const [{id:projectId}]=(await request('list_projects',{})).value
  async function call(cmd,args={}) {
    const result=await request(cmd,{projectId,...args})
    assert.equal(result.error,undefined)
    return result.value
  }
  const active=async()=>(await call('refresh_project')).works
  const role=(kind,name,root=page)=>root.getByRole(kind,{name,exact:true})
  const button=(name,root)=>role('button',name,root)
  const field=(name,root)=>role('textbox',name,root)
  const dlg=role('dialog','导入文稿')
  const newWork=role('dialog','新建作品')
  const paste=field('粘贴正文')
  const submit=async()=>{
    await button('导入为新作品').click()
    await button('确认导入').click()
    await dlg.waitFor({state:'detached'})
  }
  const main=(await active())[0]
  await call('test_search_second_document',{workId:main.id})
  await open()
  const prior=await active()
  assert.equal(prior.length,2)
  assert.equal(prior[0].id,prior[1].id)
  assert.notEqual(prior[0].documentId,prior[1].documentId)

  // Use the isolated headless test browser's clipboard on the loopback
  // origin. Compare to the bytes actually delivered by its paste event.
  await page.context().grantPermissions(['clipboard-read','clipboard-write'],{origin:new URL(page.url()).origin})
  await field('正文').press('Control+n')
  await field('作品名称',newWork).fill('潮声')
  await button('从文稿导入').click()
  await paste.waitFor()
  const replace=async(value,start,end)=>{
    await paste.focus()
    if(start===undefined)await paste.press('Control+a')
    else await paste.evaluate((el,[a,b])=>el.setSelectionRange(a,b),[start,end])
    await page.evaluate(async value=>{
      await navigator.clipboard.writeText(value)
      window.received=undefined
      document.addEventListener('paste',e=>window.received=e.clipboardData.getData('text/plain'),{capture:true,once:true})
    },value)
    await paste.press('Control+v')
    const result=await page.evaluate(()=>window.received)
    assert.equal(typeof result,'string')
    return result
  }
  const old=await replace('第一章\n第二章\n海风𠮷\n第三章\n')
  const fresh=await replace('第一章\r\n第二章\r海风𠮷\r\n第三章\r')
  const visible=raw=>raw.replace(/\r\n?/gu,'\n')
  assert.equal(visible(old),visible(fresh))
  const start=visible(fresh).indexOf('海风')
  const part=await replace('灯火\r\n潮声\r桨声',start,start+2)
  const expected=fresh.replace('海风',part)
  assert.equal(await paste.inputValue(),visible(expected))
  await button('预览分章').click()
  await button('第 3 章 · 第三章').waitFor()
  assert.equal(await field('作品名称',dlg).inputValue(),'潮声')
  await submit()
  await newWork.waitFor({state:'detached'})
  const after=await active()
  assert.equal(after.length,3)
  for(const work of prior) assert.deepEqual(after.find(w=>w.documentId===work.documentId),work)
  const imported=after.find(w=>w.id!==main.id)
  assert.equal(imported.chapters.map(c=>c.text).join(''),expected)
  assert.equal(imported.chapters.length,3)
  await open()
  assert.equal(await field('正文').getAttribute('data-document'),imported.chapters[0].id)

  // No active work. An archived namesake must remain untouched while the
  // overview opens a single new section with a different document identity.
  await call('test_search_archive',{workId:imported.id})
  await call('test_search_archive',{workId:main.id})
  await page.reload()
  await page.locator('button.recent').filter({hasText:'合成事件项目'}).click()
  await button('导入文稿').click()
  assert.deepEqual(await active(),[])
  await page.setViewportSize({width:750,height:510})
  await paste.fill('目录外的一段试稿。')
  await button('预览分章').click()
  await field('章节名称').waitFor()
  await field('作品名称',dlg).fill('潮声')
  await field('章节名称').fill('短篇')
  await button('返回选稿').click()
  await paste.fill('另一段文字')
  await button('预览分章').click()
  await button('保留原预览').click()
  await button('继续核对').click()
  assert.equal(await field('章节名称').inputValue(),'短篇')
  await button('导入为新作品').click()
  await role('dialog','确认导入').getByText(/粘贴区还有其他内容/).waitFor()
  await button('返回核对').click()
  await button('返回选稿').click()
  await button('预览分章').click()
  await button('更换稿件').click()
  await field('章节名称').waitFor()
  assert.equal(await field('章节名称').inputValue(),'第一章')
  assert.equal(await field('作品名称',dlg).inputValue(),'潮声')
  await submit()
  const [single]=await active()
  assert.notEqual(single.id,imported.id)
  assert.notEqual(single.documentId,imported.documentId)
  assert.equal(single.chapters.length,1)
  assert.equal(single.chapters[0].text,'另一段文字')
  assert.equal(single.sectioned,true)
  await open()
  assert.equal(await field('正文').inputValue(),'另一段文字')
  assert.equal(await field('正文').getAttribute('data-document'),single.chapters[0].id)
  const archived=(await call('list_works')).filter(w=>w.archived)
  assert.deepEqual(new Set(archived.map(w=>w.id)),new Set([main.id,imported.id]))
  assert.ok(!commands.includes('create_work')&&!commands.includes('edit_chapters'))
  console.log('PASS full and partial mixed-EOL paste, sibling documents, replace or resume, empty overview and archived namesake')
},{timeoutMs:14000})
