import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {desktopSchema} from './development-lineage.mjs'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,schema,commands})=>{
  assert.equal(schema,desktopSchema)
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const click=name=>button(name).click()
  const exact=name=>page.getByText(name,{exact:true})
  const review=page.getByRole('region',{name:'镜头审片',exact:true})
  const image=review.locator('img')
  const png=n=>'data:image/png;base64,'+readFileSync(new URL('./fixtures/shoreline-'+n+'.png',import.meta.url)).toString('base64')
  async function visual(name) {
    await click('视觉')
    await page.getByRole('menuitem',{name,exact:true}).click()
  }
  async function importFile(trigger) {
    await click(trigger)
    await click('导入文件')
    await page.locator('dialog.asset-dialog').waitFor({state:'detached'})
  }
  await visual('视觉资产')
  await importFile('导入素材')
  const original=await field('查看资产版本').inputValue()
  await click('关闭视觉资产')
  await visual('镜头管理')
  async function make(name,duration,pin) {
    await click('新建镜头')
    await field('镜头名称').fill(name)
    await field('预计时长（秒）').fill(duration)
    await field('画面内容').fill('合成画面 · '+name)
    if(pin){
      await field('可用素材版本').selectOption(pin)
      await click('绑定此版本')
    }
    await click('保存镜头')
    await button('选择镜头 · '+name).waitFor()
  }
  await make('海岬远景','1.250',original)
  await make('站台空镜','2.111')
  await click('关闭镜头管理')
  await visual('视觉资产')
  await importFile('导入新版本')
  assert.notEqual(await field('查看资产版本').inputValue(),original)
  await click('关闭视觉资产')
  await visual('镜头管理')
  await click('镜头审片')
  await click('1 · 海岬远景 · 00:00:00.000')
  await image.waitFor()
  await image.evaluate(img=>img.decode())
  assert.equal(await image.getAttribute('src'),png(1))
  await click('播放审片')
  await click('暂停审片')
  await field('跳转时码').fill('00:00:01.249')
  await review.getByRole('button',{name:'定位',exact:true}).click()
  await exact('00:00:01.249 / 00:00:03.361').waitFor()
  await field('跳转时码').fill('00:00:01.250')
  await review.getByRole('button',{name:'定位',exact:true}).click()
  await review.getByRole('heading',{name:'站台空镜'}).waitFor()
  await exact('尚未绑定素材').waitFor()
  await click('查看此镜头')
  assert.equal(await field('镜头名称').inputValue(),'站台空镜')

  await click('镜头审片')
  await click('上一镜')
  await image.waitFor()
  await image.evaluate(img=>img.decode())
  const saves=commands.filter(command=>command==='mutate_shot_list').length
  await click('标记已验收')
  await exact('制作状态 · 已验收').waitFor()
  assert.equal(commands.filter(command=>command==='mutate_shot_list').length,saves+1)
  await click('关闭镜头管理')
  await open()
  await visual('镜头管理')
  await click('镜头审片')
  await exact('制作状态 · 已验收').waitFor()
  await image.waitFor()
  assert.equal(await image.getAttribute('src'),png(1))
},{timeoutMs:30000})
