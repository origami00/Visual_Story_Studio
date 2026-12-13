import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,request,commands})=>{
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const click=name=>button(name).click()
  const exact=text=>page.getByText(text,{exact:true})
  const gallery=page.getByRole('dialog',{name:'故事板参考图库',exact:true})
  const list=gallery.getByRole('navigation',{name:'参考图片列表'})
  const roles=gallery.getByRole('list',{name:'图片用途'})
  const picture=title=>gallery.getByAltText(title+' · 合成海岸.png · v1')
  async function visual(name) {
    await click('视觉')
    await page.getByRole('menuitem',{name,exact:true}).click()
  }
  async function assetSubmit(action) {
    await click(action)
    await page.locator('dialog.asset-dialog').waitFor({state:'detached'})
  }
  async function saveBoard() {
    await click('保存故事板')
    await exact('已保存到项目').waitFor()
  }
  async function reference(card,version,role) {
    await click('添加引用')
    await field('引用类型').selectOption('boardItem')
    await field('固定素材版本').selectOption(version)
    await field('查找关联对象').fill(card)
    const target=field('引用目标').locator('option').filter({hasText:card})
    await target.waitFor({state:'attached'})
    await field('引用目标').selectOption(await target.getAttribute('value'))
    await field('引用用途').fill(role)
    await assetSubmit('保存')
  }

  await visual('视觉资产')
  await click('导入素材')
  await assetSubmit('导入文件')
  const original=await field('查看资产版本').inputValue()
  await click('导入新版本')
  await assetSubmit('导入文件')
  const replacement=await field('查看资产版本').inputValue()
  assert.notEqual(replacement,original)
  const projectId=(await request('list_projects',{})).value[0].id
  const assetId=(await request('read_asset_library',{projectId})).value.assets[0].id
  const binding={projectId,assetId,versionId:original}
  const pixels=(await request('preview_asset_image',binding)).value
  await click('关闭视觉资产')

  await visual('故事板')
  await click('新建故事板')
  await field('板名').fill('旧站图集')
  await click('添加分镜')
  await field('卡片标题').fill('站台主画面')
  await field('图片版本').selectOption(original)
  await click('添加笔记')
  await field('卡片标题').fill('色调备忘')
  assert.equal(await button('参考图库').isEnabled(),false)
  await saveBoard()
  await click('新建故事板')
  await field('板名').fill('其他场次')
  await click('添加分镜')
  await field('卡片标题').fill('别处图像')
  await saveBoard()
  await click('关闭视觉故事板')

  await visual('视觉资产')
  await click('引用 · 0')
  await reference('站台主画面',original,'取景构图')
  await reference('色调备忘',original,'冷色参考')
  await reference('别处图像',replacement,'异板专用')
  await click('关闭视觉资产')

  await visual('故事板')
  await field('切换故事板').selectOption({label:'旧站图集'})
  await click('序列卡片 · 色调备忘')
  await field('卡片标题').fill('色调备忘二')
  await saveBoard()
  await open()
  await visual('故事板')
  await field('切换故事板').selectOption({label:'旧站图集'})
  const writes=commands.filter(c=>c==='save_visual_board'||c==='mutate_asset_library').length
  await click('参考图库')
  await gallery.getByText('2 项图片',{exact:true}).waitFor()
  assert.deepEqual(await list.locator('li span').allTextContents(),['1 · 站台主画面','2 · 色调备忘二'])
  assert.equal(await gallery.getByText('异板专用',{exact:true}).count(),0)
  assert.equal(await gallery.getByText('v2',{exact:true}).count(),0)
  await picture('站台主画面').waitFor()
  assert.equal(await picture('站台主画面').getAttribute('src'),'data:image/png;base64,'+pixels.bytesBase64)
  await roles.getByText('卡片主图',{exact:true}).waitFor()
  await roles.getByText('取景构图',{exact:true}).waitFor()
  await list.getByRole('button',{name:/色调备忘二/}).click()
  await picture('色调备忘二').waitFor()
  await roles.getByText('冷色参考',{exact:true}).waitFor()
  await roles.getByText(/关联时为故事板修订 1，当前为 2/).waitFor()
  await gallery.getByText('合成海岸.png',{exact:true}).waitFor()
  await click('定位卡片')
  await gallery.waitFor({state:'detached'})
  const landed=button('序列卡片 · 色调备忘二')
  assert.equal(await landed.getAttribute('aria-pressed'),'true')
  await page.waitForFunction(()=>document.activeElement?.getAttribute('aria-label')==='序列卡片 · 色调备忘二')
  assert.equal(commands.filter(c=>c==='save_visual_board'||c==='mutate_asset_library').length,writes)
  await click('关闭视觉故事板')
  assert.equal((await request('test_lose_asset_fixture',binding)).error,undefined)

  await visual('故事板')
  await field('切换故事板').selectOption({label:'旧站图集'})
  await click('参考图库')
  await gallery.getByRole('region',{name:'固定图片版本'}).getByText('文件缺失',{exact:true}).waitFor()
  await click('返回故事板')
  await click('关闭视觉故事板')

  await visual('视觉资产')
  await field('查看资产版本').selectOption(original)
  await click('核验文件')
  await exact('核验结果 · 文件缺失').waitFor()
  await click('关闭视觉资产')
  await page.setViewportSize({width:480,height:820})
  await visual('故事板')
  await field('切换故事板').selectOption({label:'旧站图集'})
  await click('参考图库')
  await gallery.getByRole('region',{name:'固定图片版本'}).getByText('文件缺失',{exact:true}).first().waitFor()
  assert.equal(await picture('站台主画面').count(),0)
  assert.equal(await gallery.evaluate(el=>el.scrollWidth<=el.clientWidth),true)
  await page.keyboard.press('Escape')
  await gallery.waitFor({state:'detached'})
  await page.waitForFunction(()=>document.activeElement?.textContent?.trim()==='参考图库')
}, {
  timeoutMs:30000,
  startupTimeoutMs:600000,
  expectedError:(command,code)=>command==='preview_asset_image' && code==='ASSET_FILE_MISSING',
})
