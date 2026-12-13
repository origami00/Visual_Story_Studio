import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,request,commands})=>{
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const click=name=>button(name).click()
  const exact=text=>page.getByText(text,{exact:true})
  const order=page.getByRole('region',{name:'镜头顺序'})
  const review=page.getByRole('region',{name:'镜头审片'})
  const preflight=page.getByRole('dialog',{name:'交付前检查',exact:true})
  const row=name=>button('选择镜头 · '+name)
  async function visual(name) {
    await click('视觉')
    await page.getByRole('menuitem',{name,exact:true}).click()
  }
  async function saveShot(name) {
    await click('保存镜头')
    await exact('已保存到作品').waitFor()
    await row(name).waitFor()
  }

  await visual('视觉资产')
  await click('导入素材')
  await click('导入文件')
  await page.locator('dialog.asset-dialog').waitFor({state:'detached'})
  const versionId=await field('查看资产版本').inputValue()
  const projectId=(await request('list_projects',{})).value[0].id
  const {id:workId,documentId}=(await request('list_works',{projectId})).value[0]
  const assetId=(await request('read_asset_library',{projectId})).value.assets[0].id
  const read=async()=>(await request('read_shot_list',{projectId,workId})).value
  await click('关闭视觉资产')

  await visual('故事板')
  await click('新建故事板')
  await field('板名').fill('站台分镜板')
  await click('添加分镜')
  await field('卡片标题').fill('站台转场来源')
  await field('镜头说明').fill('合成站台画面。')
  await field('图片版本').selectOption(versionId)
  await click('保存故事板')
  await exact('已保存到项目').waitFor()
  await click('关闭视觉故事板')

  await visual('镜头管理')
  async function make(name,duration,status,pin) {
    await click('新建镜头')
    await field('镜头名称').fill(name)
    if(duration) await field('预计时长（秒）').fill(duration)
    await field('画面内容').fill('合成制作内容。')
    await field('制作状态').selectOption(status)
    if(pin) {
      await field('可用素材版本').selectOption(versionId)
      await click('绑定此版本')
    }
    await saveShot(name)
  }
  await make('开场待拍','1.5','planned',true)
  await field('选择故事板分镜').selectOption({label:'站台分镜板 / 站台转场来源'})
  await click('从分镜建镜')
  await field('镜头名称').fill('站台确认')
  await field('预计时长（秒）').fill('2')
  await field('制作状态').selectOption('approved')
  await saveShot('站台确认')
  await make('改过时长旧验收','1.125','filmed',true)
  await click('镜头审片')
  await review.locator('img').evaluate(img=>img.decode())
  await click('标记已验收')
  await review.getByText(/固定素材验收记录 · .* · v1/).waitFor()
  await click('返回镜头表')
  await field('预计时长（秒）').fill('1.250')
  await saveShot('改过时长旧验收')
  const complete=await read()
  const readOnly=await request('preview_edit_exchange',{request:{
    projectId,workId,documentId,shotRevision:complete.revision,purpose:'productionPreflight',
  }})
  assert.equal(readOnly.error,undefined)
  assert.deepEqual(readOnly.value.clips.map(clip=>clip.issue),[null,null,null])
  assert.equal(readOnly.value.fileName,null)
  assert.equal(readOnly.value.seal,null)
  await make('末镜待补','','draft',false)
  const saved=await read()
  assert.equal(saved.shots.length,4)
  assert.deepEqual(saved.shots.map(s=>s.durationMs),[1500,2000,1250,null])

  async function onlyManualBoard() {
    await field('搜索镜头或来源').fill('站台分镜板')
    await field('按制作状态筛选').selectOption('approved')
    await field('按镜头来源筛选').selectOption('board')
    await field('按制作待办筛选').selectOption('manualApproval')
    await exact('1 / 4 个镜头').waitFor()
  }
  await onlyManualBoard()
  assert.equal(await order.locator('ol>li').count(),1)
  assert.equal(await row('站台确认').locator('.sh-number').innerText(),'002')
  await row('站台确认').getByText('00:00:01.500 · 2 秒',{exact:true}).waitFor()
  assert.equal(await button('前移镜头').isEnabled(),false)
  assert.equal(await button('移除镜头').isEnabled(),false)
  assert.deepEqual(await read(),saved)
  await click('在完整镜头表中定位')
  assert.equal(await row('末镜待补').getAttribute('aria-pressed'),'true')
  await row('开场待拍').click()
  await field('镜头名称').fill('未提交的工作稿')
  assert.equal(await field('按制作状态筛选').isEnabled(),false)
  assert.equal(await button('交付前检查').isEnabled(),false)
  await click('放弃更改')
  await page.getByRole('alert').getByRole('button',{name:'放弃更改',exact:true}).click()
  assert.equal(await field('镜头名称').inputValue(),'开场待拍')
  await onlyManualBoard()

  const loss=await request('test_lose_asset_fixture',{projectId,assetId,versionId})
  assert.equal(loss.error,undefined)
  const writes=commands.filter(command=>command==='mutate_shot_list').length
  await click('交付前检查')
  await preflight.getByText(/4 个已保存镜头 · 修订 [0-9]+ · 4 个有待办/).waitFor()
  const items=preflight.getByRole('list',{name:'交付待办'}).locator(':scope > li')
  const caveat=(title,label)=>items.filter({hasText:title}).getByText(label,{exact:true})
  await caveat('站台确认','无固定素材验收记录').waitFor()
  await caveat('改过时长旧验收','固定素材验收记录需复核').waitFor()
  await caveat('末镜待补','缺固定素材').waitFor()
  await caveat('末镜待补','时长待定').waitFor()
  assert.equal(await items.getByText(/项目文件缺失/).count(),3)
  await page.setViewportSize({width:480,height:820})
  assert.equal(await preflight.evaluate(el=>el.scrollWidth<=el.clientWidth),true)
  await click('定位镜头 · 末镜待补')
  await preflight.waitFor({state:'detached'})
  await page.waitForFunction(()=>document.activeElement?.getAttribute('aria-label')==='选择镜头 · 末镜待补')
  assert.equal(await order.locator('ol>li').count(),4)
  assert.equal(await row('末镜待补').getAttribute('aria-pressed'),'true')
  assert.deepEqual(await read(),saved)
  assert.equal(commands.filter(command=>command==='mutate_shot_list').length,writes)

  await onlyManualBoard()
  // Cancel the output picker after observing the actual whole-list request.
  await page.evaluate(()=>{
    const native=window.__TAURI_INTERNALS__
    const run=native.invoke
    native.invoke=async(command,args)=>{
      if(command==='export_draft') { window.synthetic.cancelledShotExport=args;return null }
      return run.call(native,command,args)
    }
  })
  await click('导出交付单')
  await exact('已取消导出').waitFor()
  const publication=await page.evaluate(()=>window.synthetic.cancelledShotExport.text)
  assert.deepEqual([...publication.matchAll(/^[0-9]{3}  (.+?)  [[]/gm)].map(match=>match[1]),saved.shots.map(shot=>shot.title))
  assert.match(publication,/00:00:01.500/)
  await open()
  await visual('镜头管理')
  await row('末镜待补').waitFor()
  assert.equal(await order.locator('ol>li').count(),4)
  assert.deepEqual(await read(),saved)
},{
  timeoutMs:30000,
  startupTimeoutMs:600000,
  expectedError:(command,code)=>command==='preview_asset_image' && code==='ASSET_FILE_MISSING',
})
