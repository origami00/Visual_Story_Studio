import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'

await runStudio(async ({page,open,request,commands})=>{
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const click=name=>button(name).click()
  const visual=async item=>{
    await click('视觉')
    await page.getByRole('menuitem',{name:item,exact:true}).click()
  }
  const finish=async action=>{
    await click(action)
    await page.locator('dialog.asset-dialog').waitFor({state:'detached'})
  }
  const restore='选择原件恢复'
  await visual('视觉资产')
  await click('导入素材')
  await finish('导入文件')
  const oldVersion=await field('查看资产版本').inputValue()
  await click('导入新版本')
  await finish('导入文件')
  const currentVersion=await field('查看资产版本').inputValue()
  assert.notEqual(currentVersion,oldVersion)
  const projectId=(await request('list_projects',{})).value[0].id
  const read=async()=>(await request('read_asset_library',{projectId})).value
  const initial=await read()
  const [asset]=initial.assets
  const pin={projectId,assetId:asset.id,versionId:oldVersion}
  const original=await request('preview_asset_image',pin)
  assert.ok(original.value.bytesBase64)
  await click('关闭视觉资产')

  await visual('图片地图')
  await click('新建地图')
  await field('地图名称').fill('旧岸图')
  await field('固定图片版本').selectOption(oldVersion)
  await click('创建地图')
  await page.getByAltText('旧岸图 图面').waitFor()
  await click('返回写作')
  assert.equal((await request('test_lose_asset_fixture',pin)).error,undefined)

  await visual('视觉资产')
  await field('查看资产版本').selectOption(oldVersion)
  await click('核验文件')
  await page.getByText('核验结果 · 文件缺失',{exact:true}).waitFor()
  const missing=await read()
  assert.equal(missing.versions.find(v=>v.id===oldVersion).availability,'missing')
  assert.equal(missing.versions.find(v=>v.id===currentVersion).availability,'available')
  await click('关闭视觉资产')
  await open()
  await visual('视觉资产')
  await field('按使用情况筛选').selectOption('check')
  await field('查看资产版本').selectOption({label:'v1 · 合成海岸.png · 文件缺失'})
  await click(restore)
  await page.getByRole('dialog',{name:'恢复固定版本'}).getByText(/v1 ·/).waitFor()
  await click('确认恢复原件')
  await page.getByText(/与固定版本不符/).waitFor()
  assert.equal((await read()).revision,missing.revision)
  assert.equal((await request('preview_asset_image',pin)).error,'ASSET_FILE_MISSING')
  await finish('取消')

  await click(restore)
  await finish('确认恢复原件')
  await page.getByText('已恢复固定版本 v1',{exact:true}).waitFor()
  assert.equal(await field('查看资产版本').inputValue(),oldVersion)
  await click('关闭视觉资产')
  await open()
  const saved=await read()
  assert.equal(saved.revision,missing.revision+1)
  assert.deepEqual(saved.versions,initial.versions)
  assert.deepEqual((await request('preview_asset_image',pin)).value,original.value)
  await visual('图片地图')
  await page.getByAltText('旧岸图 图面').waitFor()
  assert.equal(commands.filter(c=>c==='restore_asset_file').length,2)
}, {
  testName:'studio_tests::chromium_asset_restore_transport',
  timeoutMs:30000,
  startupTimeoutMs:600000,
  expectedError:(command,code)=>
    command==='preview_asset_image' && code==='ASSET_FILE_MISSING' ||
    command==='restore_asset_file' && code==='ASSET_RESTORE_SOURCE_MISMATCH',
})
