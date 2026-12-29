import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

// All commits and refreshes go to the normal test service. Inject failures
// only at the renderer boundary, including *after* a real SQLite commit.
await runStudio(async({page,request,open,commands})=>{
  const role=(kind,name,where=page)=>where.getByRole(kind,{name,exact:true})
  const button=(name,where)=>role('button',name,where)
  const dialog=name=>role('dialog',name)
  const field=(name,where)=>role('textbox',name,where)
  const main=dialog('导入文稿')
  const preview=button('预览分章')
  const create=button('导入为新作品')
  const name=field('作品名称',main)
  const source=field('粘贴正文')
  const area=field('正文')
  const retry=button('重试原导入')
  const close=()=>page.evaluate(()=>window.synthetic.close())
  const mode=value=>page.evaluate(value=>window.fault=value,value)
  const turn=()=>page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
  const [{id:projectId}]=(await request('list_projects',{})).value
  const read=async()=>{
    const result=await request('refresh_project',{projectId})
    assert.equal(result.error,undefined)
    return result.value.works
  }
  const prior='旧的故事也可以有新的结尾。'
  const text='第一章　雾散\n　云向南走。\n第二章　归帆\n　海风从北来。\n第三章　信封\n'
  await area.fill(prior)
  await area.press('Control+n')
  const newWork=dialog('新建作品')
  await field('作品名称',newWork).fill('风的方向')
  await button('从文稿导入').click()
  await source.fill(text)
  const [old]=await read()
  assert.equal(old.chapters[0].text,prior)
  await page.evaluate(()=>{
    const send=window.testCommand
    window.attempts=[]
    window.replies=0
    window.testCommand=async(cmd,args)=>{
      const fault=window.fault
      if (cmd==='choose_manuscript_source') {
        if (fault==='cancel') return {value:null}
        if (fault==='invalid') return {value:{bytes:5,fileName:'D:\\示例\\原稿.md',encoding:'UTF-8',text:'abcde'}}
        if (fault==='read') return {error:'无法完整解码稿件。'}
      }
      if (cmd==='import_manuscript') {
        window.attempts.push(structuredClone(args))
        if (fault==='busy') return {error:'PROJECT_BUSY'}
      }
      const response=await send(cmd,args)
      if (cmd==='import_manuscript' && !response.error) {
        window.replies++
        if (fault==='lost') {
          await new Promise(finish=>window.release=finish)
          // A malformed response must not be coerced to a known refusal.
          return {error:['PROJECT_BUSY']}
        }
        if (fault==='badReceipt') response.value.chapters[1].text+='多出的字'
      }
      if (cmd==='refresh_project' && window.replies) {
        const works=response.value.works
        if (fault==='swapped') works.find(w=>w.title!=='远山').chapters.reverse()
        if (fault==='stale') works.find(w=>w.title==='远山').chapters[0].text='旧稿的过期响应'
        if (fault==='missing') response.value.works=works.filter(w=>w.title!=='远山')
        if (fault==='badDrafts') response.value.drafts={0:{}}
        if (fault==='noCatalog') delete response.value.manuscriptDocuments
      }
      return response
    }
  })
  for(const fault of ['cancel','invalid','read']) {
    await mode(fault)
    await button('选择文件').click()
    await button('选择文件').waitFor()
    assert.equal(await source.inputValue(),text)
    if(fault!=='cancel') {
      await main.getByRole('alert').waitFor()
      assert.doesNotMatch(await main.innerText(),/示例|原稿\.md/)
    }
  }
  await source.dispatchEvent('compositionstart',{data:'读'})
  await source.press('Escape')
  await close()
  await turn()
  assert.equal(await dialog('放弃导入').count(),0)
  assert.equal(await source.inputValue(),text)
  await source.dispatchEvent('compositionend',{data:'读'})
  await preview.click()
  await button('第 3 章 · 第三章　信封').waitFor()
  assert.equal(await name.inputValue(),'风的方向')
  await close()
  await button('放弃导入').click()
  assert.equal(await field('作品名称',newWork).inputValue(),'风的方向')
  await button('取消',newWork).click()
  assert.equal(await area.inputValue(),prior)
  assert.deepEqual(await read(),[old])

  // Reopen via the command palette and remove only the recognized headings.
  await area.press('F3')
  await field('查找命令').fill('导入文稿')
  await field('查找命令').press('Enter')
  await source.fill(text)
  await preview.click()
  await button('第 3 章 · 第三章　信封').waitFor()
  await name.fill('　远山 ')
  assert.equal(await create.isDisabled(),true)
  await main.getByRole('alert').filter({hasText:'同名作品'}).waitFor()
  await name.fill('风的方向')
  await role('checkbox','在正文保留标题行').uncheck()
  const chapter=field('章节名称')
  await chapter.fill('归帆')
  await button('第 2 章 · 第二章　归帆').click()
  await chapter.fill('归帆')
  await create.click()
  const confirm=dialog('确认导入')
  assert.match(await confirm.innerText(),/2 章与其他章节同名/)
  assert.match(await confirm.innerText(),/1 个空章/)
  await mode('busy')
  await button('确认导入').click()
  await main.getByRole('alert').filter({hasText:'正在使用'}).waitFor()
  assert.equal(await name.isEnabled(),true)
  assert.deepEqual(await read(),[old])
  await name.fill(' 风的去向 ')
  await mode('lost')
  await create.click()
  await button('确认导入').click()
  await page.waitForFunction(()=>window.release)
  await close()
  await turn()
  assert.equal(await dialog('放弃导入').count(),0)
  assert.equal(await page.evaluate(()=>window.synthetic.closed),false)
  await page.evaluate(()=>window.release())
  await retry.waitFor()
  const saved=await read()
  assert.equal(saved.length,2)
  const stored=saved.find(w=>w.id!==old.id)
  assert.equal(stored.title,'风的去向')
  assert.deepEqual(stored.chapters.map(c=>[c.title,c.text]),[
    ['归帆','　云向南走。\n'],['归帆','　海风从北来。\n'],['第三章　信封',''],
  ])
  await close()
  await button('关闭并稍后核对').waitFor()
  await button('继续导入').click()
  await button('查看原稿').click()
  assert.equal(await field('原稿全文').inputValue(),text)
  await button('返回核对').click()
  for (const fault of ['busy','badReceipt','swapped','stale','missing','badDrafts','noCatalog']) {
    await mode(fault)
    const n=await page.evaluate(()=>window.attempts.length)
    await retry.click()
    await page.waitForFunction(n=>window.attempts.length===n+1,n)
    await main.getByRole('alert').filter({hasText:'重试原导入'}).waitFor()
    assert.equal(await name.isDisabled(),true)
    assert.equal(await main.locator('.chapter-preview').evaluate(el=>el.inert),true)
    assert.equal(await main.getByRole('button',{name:'返回选稿'}).count(),0)
    assert.deepEqual(await read(),saved)
    assert.equal(await page.locator('textarea.prose').inputValue(),prior)
  }
  await mode('ok')
  await retry.click()
  await main.waitFor({state:'detached'})
  const attempts=await page.evaluate(()=>window.attempts)
  assert.equal(attempts.length,10)
  assert.notEqual(attempts[0].request.commandId,attempts[1].request.commandId)
  for(const attempt of attempts.slice(2))assert.deepEqual(attempt,attempts[1])
  assert.deepEqual(await read(),saved)
  assert.equal(await area.inputValue(),stored.chapters[0].text)
  assert.equal(await area.getAttribute('data-document'),stored.chapters[0].id)
  await page.locator('.chapter-select').nth(1).click()
  assert.equal(await area.inputValue(),stored.chapters[1].text)
  await open()
  assert.equal(await area.getAttribute('data-document'),stored.chapters[1].id)
  await button('总览').click()
  await button('打开',page.locator('.work-list li').filter({hasText:'远山'})).click()
  assert.equal(await area.inputValue(),prior)
  assert.deepEqual(await read(),saved)
  assert.ok(!commands.includes('create_work')&&!commands.includes('edit_chapters'))
  console.log('PASS cancel, IME, exact replay through eight faults, same-name chapters, an empty chapter and stale sibling protection')
},{timeoutMs:16000})
