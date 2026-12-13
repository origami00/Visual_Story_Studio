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
  const showNode=async()=>{
    await documents('正文变体')
    await page.getByLabel('故事节点').selectOption({label:'站台'})
  }
  const original='独立文稿的开篇。'
  const source='最后一班列车从江边经过。'
  const revised='站台灯火熄灭。'
  const rescued='列车在雨里慢慢停了下来。'
  const prose=page.locator('textarea.prose')
  const action=page.locator('textarea[data-sp-key]').first()
  await prose.fill(original)
  await page.getByTestId('open-story').click()
  await click('选择模板')
  await click('创建并使用模板')
  for(const [i,name] of ['第一幕','出发','站台'].entries()){
    await click(i?'新建子节点':'新建根节点')
    await field('节点名称').fill(name)
    await click('保存节点')
    await page.locator('.node-choice').filter({hasText:name}).waitFor()
  }
  await click('关闭')
  await showNode()
  await click('新建变体')
  await field('变体名称').fill('江畔原作')
  await click('创建')
  await field('变体正文').fill(source)
  assert.equal(await button('新建剧本版').isDisabled(),true)
  await click('保存正文')
  await click('新建剧本版')
  await field('剧本名称').fill('站台改编')
  await page.getByRole('checkbox',{name:'复制已保存的正文作为动作段落'}).check()
  // The save reaches SQLite but the renderer never receives its first reply.
  await page.evaluate(()=>{
    const send=window.testCommand
    window.testCommand=async(command,args)=>{
      const reply=await send(command,args)
      if(command!=='create_node_screenplay')return reply
      window.testCommand=send
      return {error:'MIGRATION_COMMIT_UNKNOWN'}
    }
  })
  await click('创建并打开剧本')
  await button('重试未确认操作').waitFor()
  assert.equal(await field('剧本名称').isDisabled(),true)
  await click('重试未确认操作')
  assert.equal(await action.inputValue(),source)
  await action.fill(revised)
  await click('保存剧本')
  await click('关闭剧本')
  assert.equal(await prose.inputValue(),original)
  await open()
  await showNode()
  assert.equal(await field('变体正文').inputValue(),source)
  assert.equal(await button('站台改编').count(),1)
  await click('站台改编')
  assert.equal(await action.inputValue(),revised)
  await click('剧本历史')
  await click('第 1 次记录 · 初稿')
  assert.equal(await page.locator('.creative-recovery-preview').innerText(),source)
  await click('追加恢复此剧本')
  await page.getByRole('dialog',{name:'剧本历史'}).waitFor({state:'hidden'})
  assert.equal(await action.inputValue(),source)
  await page.evaluate(()=>{
    const send=window.testCommand
    window.testCommand=(command,args)=>command==='save_screenplay'?new Promise(()=>{}):send(command,args)
  })
  await action.fill(rescued)
  await page.getByText('恢复草稿已暂存',{exact:false}).first().waitFor()
  await open()
  const recovery=page.getByRole('dialog',{name:'发现未提交的恢复草稿'})
  assert.ok((await recovery.innerText()).includes(rescued))
  await click('追加恢复')
  await recovery.waitFor({state:'hidden'})
  await documents('打开剧本 · 站台改编')
  assert.equal(await action.inputValue(),rescued)
  await click('关闭剧本')
  await showNode()
  assert.equal(await field('变体正文').inputValue(),source)
  await click('新建剧本版')
  await field('剧本名称').fill('另一种结尾')
  await click('创建并打开剧本')
  assert.equal(await action.inputValue(),'')
  await click('关闭剧本')
  await open()
  await showNode()
  await button('另一种结尾').waitFor()
  await click('站台改编')
  assert.equal(await action.inputValue(),rescued)
  await click('关闭剧本')
  assert.equal(await prose.inputValue(),original)
  assert.equal(commands.filter(k=>k==='create_node_screenplay').length,3)
  assert.ok(commands.includes('restore_screenplay'))
  assert.ok(commands.includes('resolve_creative_draft'))
},{timeoutMs:20000})
