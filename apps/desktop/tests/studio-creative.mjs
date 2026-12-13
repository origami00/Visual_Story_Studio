import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,commands})=>{
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByRole('textbox',{name,exact:true})
  const prose=page.locator('textarea.prose')
  const script=page.locator('textarea[data-sp-key]').first()
  const variant=field('变体正文')
  const documents=async name=>{
    await button('文稿').click()
    await page.getByRole('menuitem',{name,exact:true}).click()
  }
  const original='雾绕过旧站，窗外的山近了。'
  const scene='内景 车站候车厅 夜'
  const draft='内景 车站候车厅 清晨'
  const alternative='汽笛响了两遍。'
  await prose.fill(original)
  await documents('新建剧本')
  await script.fill(scene)
  await button('保存剧本').click()
  const history=page.getByRole('dialog',{name:'剧本历史',exact:true})
  const versions=history.locator('.variant-history button')
  // Control delivery of a real result so the pending state is deterministic,
  // including on slow Windows workers where the dialog opens first.
  await page.evaluate(()=>{
    const send=window.testCommand
    window.testCommand=async (cmd,args)=>{
      if(cmd!=='screenplay_history')return send(cmd,args)
      window.testCommand=send
      const pending=send(cmd,args)
      await new Promise(resolve=>{window.releaseHistory=resolve})
      return pending
    }
  })
  await button('剧本历史').click()
  await history.getByText('正在读取剧本历史…',{exact:true}).waitFor()
  assert.equal(await versions.count(),0)
  await page.evaluate(()=>window.releaseHistory())
  await versions.nth(1).waitFor()
  assert.equal(await versions.count(),2)
  await button('返回剧本').click()
  // A failed refresh may not restore a stale item from the last successful read.
  await page.evaluate(()=>{
    const send=window.testCommand
    window.testCommand=(cmd,args)=>{
      if(cmd!=='screenplay_history')return send(cmd,args)
      window.testCommand=send
      return {error:'PROJECT_BUSY'}
    }
  })
  await button('剧本历史').click()
  await history.getByRole('alert').waitFor()
  assert.equal(await versions.count(),0)
  assert.equal(await button('追加恢复此剧本').count(),0)
  await history.getByRole('button',{name:'关闭对话框'}).click()
  await button('关闭剧本').click()
  assert.equal(await prose.inputValue(),original)
  await open()
  await documents('打开剧本 · 剧本')
  assert.equal(await script.inputValue(),scene)
  // Drop the renderer before the next save can reach the service. Staging,
  // recovery and all database writes still use the real Rust implementations.
  await page.evaluate(()=>{
    const send=window.testCommand
    window.testCommand=(cmd,args)=>cmd==='save_screenplay'?new Promise(()=>{}):send(cmd,args)
  })
  await script.fill(draft)
  await page.getByText('恢复草稿已暂存',{exact:false}).first().waitFor()
  await open()
  const dialog=page.getByRole('dialog',{name:'发现未提交的恢复草稿'})
  await dialog.waitFor()
  assert.ok((await dialog.innerText()).includes(draft))
  await button('追加恢复').click()
  await dialog.waitFor({state:'hidden'})
  await documents('打开剧本 · 剧本')
  assert.equal(await script.inputValue(),draft)
  await button('剧本历史').click()
  await versions.nth(3).waitFor()
  assert.equal(await versions.count(),4)
  await button('第 3 次记录 · 恢复前').click()
  assert.equal(await page.locator('.creative-recovery-preview').innerText(),scene)
  await button('第 4 次记录 · 恢复后').click()
  assert.equal(await page.locator('.creative-recovery-preview').innerText(),draft)
  await button('返回剧本').click()
  await button('关闭剧本').click()
  await page.getByTestId('open-story').click()
  await button('选择模板').click()
  await button('创建并使用模板').click()
  for(const [i,name] of ['第一幕','出发','站台'].entries()){
    await button(i?'新建子节点':'新建根节点').click()
    await field('节点名称').fill(name)
    await button('保存节点').click()
    await page.locator('.node-choice').filter({hasText:name}).waitFor()
  }
  await button('关闭').click()
  await documents('正文变体')
  await page.getByLabel('故事节点').selectOption({label:'站台'})
  await button('新建变体').click()
  await field('变体名称').fill('笛声')
  await button('创建').click()
  await variant.fill(alternative)
  await button('保存正文').click()
  await button('复制为派生稿').click()
  await field('变体名称').fill('另一个结尾')
  await button('创建').click()
  await page.locator('.variant-toolbar strong').filter({hasText:'另一个结尾'}).waitFor()
  assert.equal(await variant.inputValue(),alternative)
  await variant.fill('始终没有听见汽笛。')
  await button('保存正文').click()
  await button('返回作品').click()
  await open()
  assert.equal(await prose.inputValue(),original)
  await documents('正文变体')
  await page.getByLabel('故事节点').selectOption({label:'站台'})
  await page.locator('.variant-list button').filter({hasText:'另一个结尾'}).click()
  await page.locator('.variant-toolbar strong').filter({hasText:'另一个结尾'}).waitFor()
  assert.equal(await variant.inputValue(),'始终没有听见汽笛。')
  await page.locator('.variant-list button').filter({hasText:'笛声'}).click()
  await page.locator('.variant-toolbar strong').filter({hasText:'笛声'}).waitFor()
  assert.equal(await variant.inputValue(),alternative)
  await page.locator('.variant-list button').filter({hasText:'另一个结尾'}).click()
  await page.locator('.variant-toolbar strong').filter({hasText:'另一个结尾'}).waitFor()
  await button('高级版本').click()
  await page.getByLabel('基线变体',{exact:true}).selectOption({label:'笛声'})
  await page.getByLabel('输入变体',{exact:true}).selectOption({label:'笛声'})
  await button('生成三方合并计划').click()
  await page.getByLabel('我已确认所选共同基线与派生关系',{exact:true}).check()
  await button('自定此段').click()
  const reconciled='两个结尾都保留，汽笛仍未响。'
  await page.getByLabel('自定冲突 conflict-1',{exact:true}).fill(reconciled)
  await button('预览完整合并结果').click()
  await page.getByLabel('我已核对预览结果，保存为新历史',{exact:true}).check()
  await button('追加保存合并结果').click()
  await variant.waitFor();assert.equal(await variant.inputValue(),reconciled)
  await button('正文历史').click()
  const variantVersions=page.locator('.variant-history button')
  await variantVersions.nth(3).waitFor();assert.equal(await variantVersions.count(),4)
  await variantVersions.nth(0).click()
  assert.equal(await page.locator('.variant-history pre').innerText(),reconciled)
  await variantVersions.nth(1).click()
  assert.equal(await page.locator('.variant-history pre').innerText(),'始终没有听见汽笛。')
  await button('返回作品').click()
  await open()
  await documents('正文变体')
  await page.getByLabel('故事节点').selectOption({label:'站台'})
  await page.locator('.variant-list button').filter({hasText:'另一个结尾'}).click()
  await page.locator('.variant-toolbar strong').filter({hasText:'另一个结尾'}).waitFor()
  assert.equal(await variant.inputValue(),reconciled)
  await page.locator('.variant-list button').filter({hasText:'笛声'}).click()
  await page.locator('.variant-toolbar strong').filter({hasText:'笛声'}).waitFor()
  assert.equal(await variant.inputValue(),alternative)
  await button('返回作品').click()
  assert.equal(await prose.inputValue(),original)
  assert.ok(commands.includes('merge_commit'))
  assert.ok(commands.includes('resolve_creative_draft'))
  assert.ok(commands.includes('save_variant'))
  assert.equal(commands.filter(cmd=>cmd==='create_screenplay').length,1)
  const browserData=await page.evaluate(()=>JSON.stringify([localStorage,sessionStorage]))
  for (const text of [draft,original,alternative]) assert.ok(!browserData.includes(text))
})
