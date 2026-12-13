import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,commands})=>{
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByRole('textbox',{name,exact:true})
  const show=async()=>{await page.getByTestId('open-story').click()}
  const text='晚风吹过山口，火车进站。'
  await page.locator('textarea.prose').fill(text)
  await show()
  await button('选择模板').click()
  await button('创建并使用模板').click()
  const node=async(name,title)=>{
    await button(name).click()
    await field('节点名称').fill(title)
    await field('摘要').fill(title+'的合成摘要')
    await button('保存节点').click()
    await page.locator('.node-choice').filter({hasText:title}).waitFor()
  }
  await node('新建根节点','离家')
  await node('新建子节点','北站')
  await node('新建子节点','重逢')
  await button('关联正文').click()
  await page.getByRole('checkbox',{name:'为此节点创建主正文版本'}).check()
  await button('保存关联').click()
  await button('解除关联').waitFor()
  assert.equal(commands.filter(x=>x==='structure_edit').length,5)
  await button('关闭').click()
  await open()
  assert.equal(await page.locator('textarea.prose').inputValue(),text)
  await show()
  await page.locator('.node-choice').filter({hasText:'重逢'}).click()
  await button('解除关联').waitFor()
  await button('本章关联节点').click()
  await page.locator('.node-choice').filter({hasText:'重逢'}).waitFor()
  await button('编辑节点').click()
  assert.equal(await field('摘要').inputValue(),'重逢的合成摘要')
  await button('取消').click()
  await button('关闭').click()
})
