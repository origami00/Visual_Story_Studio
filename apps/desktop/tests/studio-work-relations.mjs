import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

// Reuse a complete two-work project, including cross-work temporal references.
await runStudio(async({page,open,commands})=>{
  const panel=page.getByRole('dialog',{name:'作品关系',exact:true})
  const button=name=>panel.getByRole('button',{name,exact:true})
  const click=async name=>button(name).click()
  const field=name=>panel.getByLabel(name,{exact:true})
  const show=async()=>{
    await page.getByRole('button',{name:'文件',exact:true}).click()
    await page.getByRole('menuitem',{name:'作品关系',exact:true}).click()
    await button('新建关系').waitFor()
  }
  const from=(await page.title()).includes('远山')?'远山':'潮汐手记'
  const target=from==='远山'?'潮汐手记':'远山'
  await show()
  await click('新建关系')
  assert.equal(await field('来源作品').locator('option:checked').innerText(),from)
  await click('交换方向')
  assert.equal(await field('目标作品').locator('option:checked').innerText(),from)
  await field('关系名称').fill('续篇')
  await field('关系说明').fill('五年后的故事。')
  await page.keyboard.press('Escape')
  await panel.getByText('请先保存修改或取消本次编辑。').waitFor()
  await page.evaluate(()=>window.synthetic.close())
  assert.equal(await page.evaluate(()=>window.synthetic.closed),false)
  assert.equal(await field('关系名称').inputValue(),'续篇')
  await page.evaluate(()=>{
    const send=window.testCommand
    window.testCommand=async(cmd,args)=>{
      const result=await send(cmd,args)
      if(cmd!=='mutate_work_relation')return result
      window.testCommand=send
      return {error:'MIGRATION_COMMIT_UNKNOWN'}
    }
  })
  await click('保存关系')
  await button('核对保存').waitFor()
  assert.equal(await field('关系名称').isEditable(),false)
  await click('核对保存')
  await panel.getByText('已核对原操作，显示当前关系。').waitFor()
  await button('现有关联 · 1').waitFor()
  const entry=panel.locator('article')
  assert.equal(await entry.count(),1)
  assert.deepEqual(await entry.locator('.wr-names button').allTextContents(),[target,from])
  await click('编辑关系')
  await field('关系说明').fill('五年后的故事。\n共用港钟设定。')
  await click('保存修改')
  await entry.getByText(/第 2 版/).waitFor()
  await field('查找作品关系').fill('空空')
  assert.equal(await entry.count(),0)
  await field('查找作品关系').fill('港钟')
  await click('解除关系')
  await click('确认解除')
  await entry.getByText(/第 3 版/).waitFor()
  await click('现有关联 · 0')
  assert.equal(await entry.count(),0)
  await click('已解除 · 1')
  await click('恢复关系')
  await click('确认恢复')
  await entry.getByText(/第 4 版/).waitFor()
  await click('关闭作品关系')
  await open()
  await show()
  await entry.getByText(/共用港钟设定/).waitFor()
  assert.equal(await entry.count(),1)
  await click('打开作品 · '+target)
  await panel.waitFor({state:'hidden'})
  await page.waitForFunction(name=>document.title.includes(name),target)
  assert.equal(commands.filter(c=>c==='mutate_work_relation').length,5)
  assert.ok(commands.filter(c=>c==='work_relation_directory').length>=3)
},{testName:'timelines::proof_tests::chromium_transport',timeoutMs:18000,startupTimeoutMs:900000})
