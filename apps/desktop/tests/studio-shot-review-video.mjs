import assert from 'node:assert/strict'
import {desktopSchema} from './development-lineage.mjs'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,schema,commands})=>{
  assert.equal(schema,desktopSchema)
  const click=name=>page.getByRole('button',{name,exact:true}).click()
  const field=name=>page.getByLabel(name,{exact:true})
  async function visual(name) {
    await click('视觉')
    await page.getByRole('menuitem',{name,exact:true}).click()
  }
  await visual('视觉资产')
  for(const trigger of ['导入素材','导入新版本','导入素材']){
    await click(trigger)
    await click('导入文件')
    await page.locator('dialog.asset-dialog').waitFor({state:'detached'})
  }
  const version=await field('查看资产版本').inputValue()
  await click('关闭视觉资产')
  await visual('镜头管理')
  await click('新建镜头')
  await field('镜头名称').fill('合成动态镜头')
  await field('画面内容').fill('原创合成图形的移动。')
  await field('预计时长（秒）').fill('1.5')
  await field('可用素材版本').selectOption(version)
  await click('绑定此版本')
  await click('保存镜头')
  await page.getByRole('button',{name:'选择镜头 · 合成动态镜头',exact:true}).waitFor()
  await click('镜头审片')
  const video=page.locator('.sh-review-frame video')
  await video.waitFor()
  await page.waitForFunction(()=>document.querySelector('.sh-review-frame video')?.videoWidth===80)
  await click('播放审片')
  await page.waitForFunction(()=>document.querySelector('.sh-review-frame video')?.currentTime>0.13)
  await click('暂停审片')
  assert.equal(await video.evaluate(element=>element.paused),true)
  await field('跳转时码').fill('00:00:00.875')
  await click('定位')
  await page.waitForFunction(()=>Math.abs(document.querySelector('.sh-review-frame video')?.currentTime-0.875)<0.05)
  const blob=await video.getAttribute('src')
  assert.match(blob,/^blob:/)
  await click('查看此镜头')
  assert.equal(await field('镜头名称').inputValue(),'合成动态镜头')
  assert.equal(await page.evaluate(async url=>fetch(url).then(()=>false,()=>true),blob),true)
  assert.equal(commands.filter(command=>command==='preview_asset_playback').length,1)
},{testName:'studio_tests::chromium_playback_transport',timeoutMs:30000})
