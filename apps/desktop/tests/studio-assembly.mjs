import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,commands})=>{
  const button=name=>page.getByRole('button',{name,exact:true})
  const click=name=>button(name).click()
  const field=name=>page.getByRole('textbox',{name,exact:true})
  const documents=async name=>{
    await click('文稿')
    await page.getByRole('menuitem',{name,exact:true}).click()
  }
  const assemble=()=>documents('跨版本组稿')
  const original='这段独立的正文不会因组稿而改变。'
  const a='晚车沿河缓缓南行。'
  const b='晚车驶进了雾中。'
  const c='广场上只剩下一把伞。'
  const prose=page.locator('textarea.prose')
  await prose.fill(original)
  await page.getByTestId('open-story').click()
  await click('选择模板')
  await click('创建并使用模板')
  for(const [i,title] of ['第一幕','出发','站台','广场'].entries()){
    if(i===3)await page.locator('.node-choice').filter({hasText:'出发'}).first().click()
    await click(i?'新建子节点':'新建根节点')
    await field('节点名称').fill(title)
    await click('保存节点')
    await page.locator('.node-choice').filter({hasText:title}).first().waitFor()
  }
  await click('关闭')
  await documents('正文变体')
  const node=page.getByLabel('故事节点')
  const create=async(name,text,copy=false)=>{
    await click(copy?'复制为派生稿':'新建变体')
    await field('变体名称').fill(name)
    await click('创建')
    await page.locator('.variant-toolbar strong').filter({hasText:name}).waitFor()
    await field('变体正文').fill(text)
    await click('保存正文')
  }
  await node.selectOption({label:'站台'})
  await create('原始稿',a)
  await create('另一稿',b,true)
  await node.selectOption({label:'广场'})
  await create('场景稿',c)
  await click('返回作品')
  await assemble()
  const preview=page.locator('.assembly-preview article')
  const parts=preview.locator('section > div')
  const name=field('文档名称')
  await name.fill('旅程选编')
  for(const label of ['站台 · 另一稿','广场 · 场景稿','站台 · 另一稿','站台 · 原始稿']) await click('加入 '+label)
  await click('上移第 4 段')
  await page.getByRole('checkbox',{name:'显示节点标题'}).last().uncheck()
  assert.deepEqual(await parts.allTextContents(),[b,c,a,b])
  assert.deepEqual(await preview.locator('h2').allTextContents(),['站台','广场','站台'])
  await page.evaluate(()=>window.synthetic.close())
  await click('继续编辑')
  // Lose only the first acknowledgement. The real transaction has committed.
  await page.evaluate(()=>{
    const send=window.testCommand
    window.testCommand=async(cmd,args)=>{
      const reply=await send(cmd,args)
      if(cmd!=='save_assembly')return reply
      window.testCommand=send
      return {error:'MIGRATION_COMMIT_UNKNOWN'}
    }
  })
  await click('保存组稿')
  await button('核对保存').waitFor()
  assert.equal(await name.isDisabled(),true)
  await click('核对保存')
  await page.getByText(/已核对上次保存/).waitFor()
  assert.equal(await page.getByLabel('组稿文档').locator('option').count(),1)
  await click('移除第 2 段')
  await click('保存组稿')
  await page.getByText('已保存编排 · 第 2 版').waitFor()
  await click('编排历史')
  await click('载入第 1 版 · 旅程选编 · 4 段')
  assert.deepEqual(await parts.allTextContents(),[b,c,a,b])
  await click('保存组稿')
  await page.getByText('已保存编排 · 第 3 版').waitFor()
  await click('导出组稿')
  const sample=page.getByTestId('export-sample')
  await sample.waitFor()
  const excerpt=await sample.innerText()
  assert.ok(excerpt.indexOf(b)<excerpt.indexOf(c)&&excerpt.indexOf(c)<excerpt.indexOf(a)&&excerpt.indexOf(a)<excerpt.lastIndexOf(b))
  assert.equal((await page.getByTestId('export-summary').getAttribute('data-source-hash')).length,64)
  await page.getByRole('dialog').getByRole('button',{name:'关闭',exact:true}).click()
  await click('返回作品')
  assert.equal(await page.evaluate(()=>window.synthetic.closed),false)
  assert.equal(await prose.inputValue(),original)
  await open()
  await documents('正文变体')
  await node.selectOption({label:'站台'})
  await page.locator('.variant-list button').filter({hasText:'另一稿'}).click()
  const updated='晚车停在林间。'
  await field('变体正文').fill(updated)
  await click('保存正文')
  await click('返回作品')
  await open()
  await assemble()
  await preview.getByRole('heading',{name:'旅程选编'}).waitFor()
  assert.deepEqual(await parts.allTextContents(),[updated,c,a,updated])
  assert.equal(await preview.locator('h2').count(),3)
  assert.equal(commands.filter(cmd=>cmd==='save_assembly').length,4)
  assert.ok(commands.includes('assembly_history')&&commands.includes('preview_export'))
  const stored=await page.evaluate(()=>JSON.stringify([localStorage,sessionStorage]))
  for(const text of [a,b,c,updated,original])assert.ok(!stored.includes(text))
},{timeoutMs:15000})
