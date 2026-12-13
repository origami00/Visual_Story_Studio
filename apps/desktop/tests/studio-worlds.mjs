import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,commands})=>{
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const exact=name=>page.getByText(name,{exact:true})
  const show=async name=>{
    await button('故事').click()
    await page.getByRole('menuitem',{name,exact:true}).click()
  }
  await show('人物档案与关系')
  await button('新建人物').click()
  await field('项目姓名').fill('林渡')
  await field('人物简介').fill('她带着旧站的钥匙。')
  await button('保存').click()
  await page.locator('.cast-person h2').filter({hasText:'林渡'}).waitFor()
  await button('世界观').click()
  await button('世界档案').click()
  for(const world of ['北岸','南岛']){
    await button('新建世界').click()
    await field('世界名称').fill(world)
    await button('创建世界').click()
    await page.locator('.wbw-detail h2').filter({hasText:world}).waitFor()
  }
  await button('设定库').click()
  await button('新增设定').click()
  await field('设定名称').fill('北岸旧站')
  await field('设定分类').fill('地点')
  await field('归属世界').selectOption({label:'北岸'})
  await button('提交提案').click()
  await button('提交确认').click()
  await button('确认设定').click()
  await button('确认采用').click()
  // The review desk displays the proposed heading before the write returns.
  // Only the canonical library shows the confirmed revision.
  await page.locator('.wb-heading').filter({has:page.locator('.wb-confirmed')})
    .filter({hasText:'北岸旧站'}).getByText('已确认 · 版本 1',{exact:true}).waitFor()
  await button('关闭资料面板').click()
  await show('故事事件与因果网络')
  await button('新建事件').click()
  await field('事件名称').fill('末班车抵达')
  await button('保存事件').click()
  await page.locator('.ev-fact h2').filter({hasText:'末班车抵达'}).waitFor()
  await button('关闭故事事件').click()
  await show('多世界与时间线')
  const choose=async world=>{
    const control=field('选择世界')
    await control.selectOption({label:world})
  }
  for (const [world,line] of [['北岸','旧站时刻'],['南岛','海岛时刻']]){
    await choose(world)
    await button('新时间线').click()
    await field('时间线名称').fill(line)
    await button('保存时间线').click()
    await page.locator('.tl-title h2').filter({hasText:line}).waitFor()
    await button('定位事件').click()
    await field('本地时间描述').fill(world+'傍晚')
    await button('保存事件时间').click()
    await page.locator('dialog.tl-dialog').waitFor({state:'detached'})
  }
  await button('关闭叙事时空').click()
  await open()
  await show('多世界与时间线')
  for(const world of ['北岸','南岛']) {
    await choose(world)
    await page.locator('.tl-content').getByText(world+'傍晚',{exact:false}).first().waitFor()
  }
  await button('关闭叙事时空').click()
  await show('世界观与设定集')
  // The review desk displays the proposed heading before the write returns.
  // Only the canonical library shows the confirmed revision.
  await page.locator('.wb-heading').filter({has:page.locator('.wb-confirmed')})
    .filter({hasText:'北岸旧站'}).getByText('已确认 · 版本 1',{exact:true}).waitFor()
  await button('人物').click()
  await exact('她带着旧站的钥匙。').waitFor()
  assert.equal(commands.filter(x=>x==='mutate_timeline_graph').length,4)
  assert.equal(commands.filter(x=>x==='character_commit').length,1)
  assert.equal(commands.filter(x=>x==='worldbook_commit').length,5)
})
