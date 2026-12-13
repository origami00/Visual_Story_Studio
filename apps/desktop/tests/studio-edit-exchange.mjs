import assert from 'node:assert/strict'
import {desktopSchema} from './development-lineage.mjs'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,commands,schema})=>{
  assert.equal(schema,desktopSchema)
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const click=name=>button(name).click()
  const exchange=page.getByRole('dialog',{name:'剪辑时间线交换',exact:true})
  const rows=exchange.getByRole('list',{name:'时间线预览',exact:true}).getByRole('listitem')
  async function visual(name) {
    await click('视觉')
    await page.getByRole('menuitem',{name,exact:true}).click()
  }
  await visual('视觉资产')
  await click('导入素材')
  await click('导入文件')
  await page.locator('dialog.asset-dialog').waitFor({state:'detached'})
  const version=await field('查看资产版本').inputValue()
  await click('导入新版本')
  await click('导入文件')
  await page.locator('dialog.asset-dialog').waitFor({state:'detached'})
  assert.notEqual(await field('查看资产版本').inputValue(),version)
  await click('关闭视觉资产')
  await visual('镜头管理')
  const names=['开场 · 站台','林渡 🌊','雨夜','补拍','跨日镜头']
  async function make(name,seconds,pin) {
    await click('新建镜头')
    await field('镜头名称').fill(name)
    if(seconds!==null)await field('预计时长（秒）').fill(seconds)
    if(pin){
      await field('可用素材版本').selectOption(pin)
      await click('绑定此版本')
    }
    await click('保存镜头')
    await button('选择镜头 · '+name).waitFor()
  }
  await make(names[0],'0.062')
  await make(names[1],'0.062',version)
  await make(names[2],'0.062')
  await make(names[3],null)
  await click('剪辑时间线交换')
  await exchange.getByText('镜头时长未定。',{exact:true}).waitFor()
  assert.equal(await button('选择文件夹并导出 OTIO').isEnabled(),false)
  await click('返回镜头表')
  await click('选择镜头 · '+names[3])
  await field('预计时长（秒）').fill('0.001')
  await click('保存镜头')
  await click('剪辑时间线交换')
  await exchange.getByText('在所选帧率下不足一帧。',{exact:true}).waitFor()
  assert.equal(await button('选择文件夹并导出 OTIO').isEnabled(),false)
  await click('返回镜头表')
  await field('预计时长（秒）').fill('0.250')
  await click('保存镜头')
  await make(names[4],'86400')

  await click('关闭镜头管理')
  await open()
  await visual('镜头管理')
  await click('剪辑时间线交换')
  await exchange.getByText(/2073610 帧 · 1日 \+ 00:00:00:10/).waitFor()
  const row=rows.nth(1)
  await row.getByText(/绝对帧 1–3/).waitFor()
  await row.getByText('1 项版本记录',{exact:true}).waitFor()
  await field('剪辑帧率').selectOption({label:'29.97（30000/1001）'})
  await row.getByText(/绝对帧 2–4/).waitFor()
  await field('剪辑帧率').selectOption({label:'24'})
  await row.getByText(/绝对帧 1–3/).waitFor()

  await page.evaluate(()=>{
    const invoke=window.testCommand
    window.testCommand=(cmd,args)=>{
      if(cmd==='publish_edit_exchange')window.savedTimelineRequest=args
      return invoke(cmd,args)
    }
  })
  await click('选择文件夹并导出 OTIO')
  const receipt=exchange.getByText(/^已导出剪辑时间线 · edit-timeline-/)
  await receipt.waitFor()
  const name=(await receipt.innerText()).split(' · ').at(-1)
  const result=await page.evaluate(async name=>{
    const projects=await window.testCommand('list_projects',{})
    return window.testCommand('reopen_edit_exchange_fixture',{projectId:projects.value[0].id,name})
  },name)
  assert.equal(result.error,undefined)
  assert.match(name,/^edit-timeline-[a-f0-9]{20}\.otio$/)
  const bytes=result.value
  assert.ok(!bytes.includes('target_url')&&!bytes.includes('assets/vss-')&&!bytes.includes('file:///'))
  const timeline=JSON.parse(bytes)
  assert.equal(timeline.OTIO_SCHEMA,'Timeline.1')
  assert.equal(timeline.tracks.OTIO_SCHEMA,'Stack.1')
  assert.deepEqual(timeline.metadata.vss.frameRate,{numerator:24,denominator:1})
  assert.deepEqual(timeline.global_start_time,{OTIO_SCHEMA:'RationalTime.1',rate:24,value:0})
  const track=timeline.tracks.children[0]
  assert.equal(track.OTIO_SCHEMA,'Track.1')
  assert.equal(track.kind,'Video')
  assert.deepEqual(track.children.map(clip=>clip.OTIO_SCHEMA),names.map(()=> 'Clip.2'))
  assert.deepEqual(track.children.map(clip=>clip.name),names)
  assert.deepEqual(track.children.map(clip=>clip.source_range.duration.value),[1,2,1,6,2073600])
  assert.deepEqual(track.children.map(clip=>clip.metadata.vss.timelineInFrame),[0,1,3,4,10])
  assert.equal(track.children.every(clip=>clip.media_references[clip.active_media_reference_key].OTIO_SCHEMA==='MissingReference.1'),true)
  const pin=track.children[1].metadata.vss.pinnedMedia[0]
  assert.equal(pin.versionId,version)
  assert.equal(pin.versionNumber,1)
  assert.match(pin.registeredSha256,/^[0-9a-f]{64}$/)
  assert.equal(pin.fileState,'hash_verified')
  const duplicate=await page.evaluate(()=>window.testCommand('verify_edit_exchange_no_clobber_fixture',window.savedTimelineRequest))
  assert.equal(duplicate.error,undefined)
  assert.equal(duplicate.value,true)
  assert.equal(commands.filter(command=>command==='publish_edit_exchange').length,1)
},{timeoutMs:40000,startupTimeoutMs:900000})
