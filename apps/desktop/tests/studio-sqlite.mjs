import { desktopSchema } from './development-lineage.mjs'
import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,commands,schema})=>{
  assert.equal(schema,desktopSchema)
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const selected=title=>page.locator('.ev-fact').getByRole('heading',{name:title,exact:true}).waitFor()
  const show=async()=>{
    await button('故事').click()
    await page.getByRole('menuitem',{name:'故事事件与因果网络'}).click()
    await button('新建事件').waitFor()
  }
  const text='远山有了回音。\n第二行，不能丢。'
  await page.locator('textarea.prose').fill(text)
  await show()
  assert.ok(commands.includes('save_document'))
  assert.ok(commands.indexOf('save_document')<commands.indexOf('read_event_graph'))
  for (const name of ['回声抵达','来信寄出']){
    await button('新建事件').click()
    await field('事件名称').fill(name)
    if (name==='回声抵达'){
      await field('事实描述').fill('山谷\n第一声。')
      await page.evaluate(()=>window.synthetic.close())
      await page.locator('.story-panel-notice').waitFor()
      assert.equal(await page.evaluate(()=>window.synthetic.closed),false)
      await field('事实描述').press('Escape')
      await button('继续编辑').click()
      assert.equal(await field('事件名称').inputValue(),name)
      assert.equal(commands.includes('mutate_event_graph'),false)
    }
    await button('保存事件').click()
    await selected(name)
  }
  await button('连接事件').click()
  await button('保存关系').click()
  await button('编辑关系 · 来信寄出 → 回声抵达').waitFor()
  await button('关联作品').click()
  await field('作品使用说明').fill('本作序章首次提到此事。')
  await button('保存作品使用').click()
  await button('编辑作品使用 · 远山').waitFor()
  await button('关闭故事事件').click()
  await page.locator('dialog.story-panel').waitFor({state:'detached'})
  assert.equal(await page.locator('textarea.prose').inputValue(),text)
  await open() // Drops SQLite, verifies the migration ledger and reopens the same file.
  assert.equal(await page.locator('textarea.prose').inputValue(),text)
  await show()
  await page.locator('.ev-list button').filter({hasText:'来信寄出'}).click()
  await button('编辑关系 · 来信寄出 → 回声抵达').waitFor()
  await button('编辑作品使用 · 远山').click()
  assert.equal(await field('作品使用说明').inputValue(),'本作序章首次提到此事。')
  await button('取消').click()
  assert.equal(commands.filter(x=>x==='mutate_event_graph').length,4)
  await button('全图').click()
  assert.equal(await page.getByRole('button',{name:/^图中事件 · /}).count(),2)
  if(process.env.VSS_EVIDENCE_IMAGE)await page.screenshot({path:process.env.VSS_EVIDENCE_IMAGE})
  await page.keyboard.press('Escape')
  await page.locator('dialog.story-panel').waitFor({state:'detached'})
  await page.evaluate(()=>window.synthetic.close())
  await page.waitForFunction(()=>window.synthetic.closed)
})
