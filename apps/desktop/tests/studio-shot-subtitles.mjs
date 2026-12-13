import assert from 'node:assert/strict'
import {desktopSchema} from './development-lineage.mjs'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,request,schema})=>{
  assert.equal(schema,desktopSchema)
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const click=name=>button(name).click()
  const dialog=page.getByRole('dialog',{name:'镜头对白字幕',exact:true})
  const exact=text=>dialog.getByText(text,{exact:true})
  const rows=dialog.getByRole('list',{name:'对白字幕预览',exact:true}).getByRole('listitem')
  async function native(command,args){
    const reply=await request(command,args)
    assert.equal(reply.error,undefined,command)
    return reply.value
  }
  async function showShots(){
    await click('视觉')
    await page.getByRole('menuitem',{name:'镜头管理',exact:true}).click()
  }
  async function make(title,seconds,dialogue){
    await click('新建镜头')
    await field('镜头名称').fill(title)
    if(seconds!==null)await field('预计时长（秒）').fill(seconds)
    await field('台词').fill(dialogue)
    await click('保存镜头')
    await button('选择镜头 · '+title).waitFor()
  }
  async function publish(label,ext){
    await click('选择文件夹并导出 '+label)
    const receipt=dialog.getByText(/^已导出镜头对白字幕 · shot-dialogue-/)
    await receipt.waitFor()
    const name=(await receipt.innerText()).split(' · ').at(-1)
    assert.match(name,/^shot-dialogue-[a-f0-9]{20}\.(srt|vtt)$/)
    assert.equal(name.split('.').at(-1),ext)
    return name
  }

  const projectId=(await native('list_projects',{}))[0].id
  const {id:workId,documentId}=(await native('list_works',{projectId}))[0]
  const scope={projectId,workId}
  const read=()=>native('read_shot_list',scope)
  const reopenFile=name=>native('reopen_shot_subtitles_fixture',{projectId,name})

  await showShots()
  await click('导出对白字幕')
  await exact('镜头表为空。添加镜头后可预览字幕。').waitFor()
  assert.equal(await button('选择文件夹并导出 SRT').isEnabled(),false)
  await click('返回镜头表')
  await make('开场台词','1.250','第一句\n\n第二句\t续行')
  await make('无对白反应',null,'')
  await make('最后台词','0.040','最后一句。')
  await click('导出对白字幕')
  await exact('镜头时长未定。').waitFor()
  await exact('前序镜头时长未定，无法确定本镜头起点。').waitFor()
  assert.equal(await button('选择文件夹并导出 SRT').isEnabled(),false)
  await click('返回镜头表')
  await click('选择镜头 · 无对白反应')
  await field('预计时长（秒）').fill('1.500')
  assert.equal(await button('导出对白字幕').isEnabled(),false)
  await click('保存镜头')
  await click('关闭镜头管理')
  await open()
  await showShots()
  await field('搜索镜头或来源').fill('最后台词')
  assert.equal(await field('筛选结果').innerText(),'1 / 3 个镜头')
  await click('导出对白字幕')
  await rows.nth(0).getByText('00:00:00,000 → 00:00:01,250',{exact:true}).waitFor()
  await rows.nth(0).getByText('写入时制表符替换为四个空格、移除空白行。',{exact:true}).waitFor()
  await rows.nth(1).getByText('00:00:01,250 → 00:00:02,750',{exact:true}).waitFor()
  await rows.nth(1).getByText('无对白',{exact:true}).waitFor()
  await rows.nth(2).getByText('00:00:02,750 → 00:00:02,790',{exact:true}).waitFor()
  const snapshot=await read()
  const srt=await publish('SRT','srt')
  const srtBytes='1\n00:00:00,000 --> 00:00:01,250\n第一句\n第二句    续行\n\n2\n00:00:02,750 --> 00:00:02,790\n最后一句。\n\n'
  assert.equal(await reopenFile(srt),srtBytes)
  await click('返回镜头表')
  await click('导出对白字幕')
  await click('选择文件夹并导出 SRT')
  await dialog.getByRole('alert').filter({hasText:'此文件夹已存在同名字幕。可以选择另一个文件夹。'}).waitFor()
  assert.equal(await reopenFile(srt),srtBytes)

  await field('字幕格式').selectOption('vtt')
  await rows.nth(2).getByText('00:00:02.750 → 00:00:02.790',{exact:true}).waitFor()
  const obsoleteName=(await dialog.locator('.sh-subtitle-file').innerText())
  snapshot.shots[2].brief.dialogue='<b>火 & 海</b> --> 下一句'
  const revised=await native('mutate_shot_list',{request:{...scope,documentId,expectedRevision:snapshot.revision,
    commandId:crypto.randomUUID(),action:{kind:'putShot',shot:snapshot.shots[2]}}})
  await click('选择文件夹并导出 WebVTT')
  await dialog.getByRole('alert').filter({hasText:'预览对应的镜头表已更新。请读取最新镜头表并重新预览。'}).waitFor()
  assert.equal(await button('选择文件夹并导出 WebVTT').isEnabled(),false)
  assert.equal((await request('reopen_shot_subtitles_fixture',{projectId,name:obsoleteName})).error,'SHOT_SUBTITLES_IO')
  await click('读取最新镜头表')
  await click('导出对白字幕')
  await exact('SRT 无法稳定保留对白中的尖括号或字符实体。可选用 WebVTT。').waitFor()
  assert.equal(await button('选择文件夹并导出 SRT').isEnabled(),false)
  await field('字幕格式').selectOption('vtt')
  await rows.nth(2).getByText('写入时将 &、<、> 编码为 WebVTT 字符实体。',{exact:true}).waitFor()
  const escaped='&lt;b&gt;火 &amp; 海&lt;/b&gt; --&gt; 下一句'
  assert.equal(await rows.nth(2).getByLabel('字幕文件中的对白').innerText(),escaped)
  assert.equal(await rows.nth(2).locator('pre b').count(),0)
  const vtt=await publish('WebVTT','vtt')
  assert.notEqual(vtt,obsoleteName)
  const vttBytes='WEBVTT\n\n1\n00:00:00.000 --> 00:00:01.250\n第一句\n第二句    续行\n\n2\n00:00:02.750 --> 00:00:02.790\n'+escaped+'\n\n'
  const reopenedVtt=await reopenFile(vtt)
  assert.equal(reopenedVtt,vttBytes)
  const parsed=await page.evaluate(async bytes=>{
    const video=document.createElement('video')
    const track=document.createElement('track')
    const url=URL.createObjectURL(new Blob([bytes],{type:'text/vtt'}))
    track.kind='subtitles'
    track.srclang='zh'
    try{
      const loaded=new Promise((resolve,reject)=>{
        track.addEventListener('load',resolve,{once:true})
        track.addEventListener('error',()=>reject(Error('Chromium could not parse the WebVTT file')),{once:true})
      })
      video.append(track)
      document.body.append(video)
      track.src=url
      track.track.mode='hidden'
      await Promise.race([loaded,new Promise((_,reject)=>setTimeout(()=>reject(Error('WebVTT parse timed out')),5000))])
      return [...track.track.cues].map(cue=>[cue.startTime,cue.endTime,cue.getCueAsHTML().textContent])
    }finally{
      video.remove()
      URL.revokeObjectURL(url)
    }
  },reopenedVtt)
  assert.deepEqual(parsed,[[0,1.25,'第一句\n第二句    续行'],[2.75,2.79,'<b>火 & 海</b> --> 下一句']])
  await click('返回镜头表')
  await click('关闭镜头管理')
  await open()
  assert.deepEqual(await read(),revised)
  assert.equal(await reopenFile(srt),srtBytes)
  assert.equal(await reopenFile(vtt),vttBytes)
},{
  timeoutMs:40000,startupTimeoutMs:900000,
  expectedError:(command,code)=>command==='publish_shot_subtitles'&&['SHOT_SUBTITLES_EXISTS','REVISION_CONFLICT'].includes(code),
})
