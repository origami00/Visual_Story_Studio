import assert from 'node:assert/strict'
import {desktopSchema} from './development-lineage.mjs'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,commands,schema})=>{
  assert.equal(schema,desktopSchema)
  const button=name=>page.getByRole('button',{name,exact:true})
  const version=page.getByRole('combobox',{name:'查看资产版本',exact:true})
  const audio=page.locator('.asset-playback audio')
  const video=page.locator('.asset-playback video')
  const seek=page.getByRole('slider',{name:'播放位置',exact:true})
  async function library(){
    await button('视觉').click()
    await page.getByRole('menuitem',{name:'视觉资产',exact:true}).click()
  }
  async function importAsset(name){
    await button(name).click()
    await button('导入文件').click()
    await page.locator('dialog.asset-dialog').waitFor({state:'detached'})
  }

  await library()
  await importAsset('导入素材')
  const first=await version.inputValue()
  await button('打开音频预览').click()
  await button('播放').click()
  await page.waitForFunction(()=>document.querySelector('.asset-playback audio')?.currentTime>0.13)
  await button('暂停').click()
  assert.equal(await audio.evaluate(el=>el.paused),true)
  await seek.fill('1.2')
  await page.waitForFunction(()=>Math.abs(document.querySelector('.asset-playback audio')?.currentTime-1.2)<0.04)
  const firstUrl=await audio.getAttribute('src')
  assert.match(firstUrl,/^blob:/)
  await importAsset('导入新版本')
  const second=await version.inputValue()
  assert.notEqual(first,second)
  await audio.waitFor({state:'detached'})
  assert.equal(await page.evaluate(async url=>fetch(url).then(()=>false,()=>true),firstUrl),true)

  // Deliver a real typed response after changing the selected version.
  await page.evaluate(()=>{
    const invoke=window.testCommand
    window.testCommand=async (command,args)=>{
      if(command!=='preview_asset_playback')return invoke(command,args)
      window.testCommand=invoke
      const reply=await invoke(command,args)
      await new Promise(resolve=>{window.releasePlayback=resolve})
      return reply
    }
  })
  await button('打开音频预览').click()
  await page.waitForFunction(()=>typeof window.releasePlayback==='function')
  await version.selectOption(first)
  await page.evaluate(()=>window.releasePlayback())
  await audio.waitFor({state:'detached'})
  await button('打开音频预览').click()
  await button('播放').click()
  const restoredUrl=await audio.getAttribute('src')
  assert.notEqual(restoredUrl,firstUrl)
  await button('关闭预览').click()

  await importAsset('导入素材')
  await button('打开视频预览').click()
  await button('播放').click()
  await page.waitForFunction(()=>document.querySelector('.asset-playback video')?.currentTime>0.13)
  await button('暂停').click()
  await seek.fill('1.1')
  await page.waitForFunction(()=>Math.abs(document.querySelector('.asset-playback video')?.currentTime-1.1)<0.04)
  assert.deepEqual(await video.evaluate(el=>[el.videoWidth,el.videoHeight,el.paused]),[80,60,true])
  await button('关闭视觉资产').click()
  await open()
  await library()
  await page.getByRole('button',{name:/合成动态/}).click()
  await button('打开视频预览').click()
  await button('播放').click()
  assert.equal(await video.evaluate(el=>el.videoWidth),80)
  await importAsset('导入素材')
  await button('另存附件副本').click()
  await page.getByText('已另存附件副本 · 合成说明.txt',{exact:true}).waitFor()
  await button('关闭视觉资产').click()
  assert.equal(commands.filter(name=>name==='import_asset').length,4)
  assert.equal(commands.filter(name=>name==='copy_asset_attachment').length,1)
  assert.equal(commands.filter(name=>name==='preview_asset_playback').length,5)
},{testName:'studio_tests::chromium_playback_transport'})
