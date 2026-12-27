import assert from 'node:assert/strict'
import {desktopSchema} from './development-lineage.mjs'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,request,schema})=>{
  assert.equal(schema,desktopSchema)
  const button=name=>page.getByRole('button',{name,exact:true})
  const click=name=>button(name).click()
  const field=name=>page.getByLabel(name,{exact:true})
  const saved=message=>page.getByText(message,{exact:true}).waitFor()
  const assembly=page.getByRole('dialog',{name:'从故事板批量建镜',exact:true})
  const list=assembly.getByRole('list',{name:'分镜建镜预览',exact:true})
  const row=name=>list.getByRole('listitem').filter({has:page.getByText(name,{exact:true})})
  const pick=name=>assembly.getByRole('checkbox',{name:'选择分镜 · '+name,exact:true})
  const confirm=()=>click('确认生成镜头草稿')
  const edit=name=>click('选择镜头 · '+name)
  async function native(command,args={}){
    const reply=await request(command,args)
    assert.equal(reply.error,undefined,command)
    return reply.value
  }
  async function visual(name){
    await click('视觉')
    await page.getByRole('menuitem',{name,exact:true}).click()
  }

  const projectId=(await native('list_projects'))[0].id
  const {id:workId,documentId}=(await native('list_works',{projectId}))[0]
  const scope={projectId,workId}
  const context={...scope,documentId}
  const read=()=>native('read_shot_list',scope)
  await visual('视觉资产')
  await click('导入素材')
  await click('导入文件')
  await page.locator('dialog.asset-dialog').waitFor({state:'detached'})
  const versionId=await field('查看资产版本').inputValue()
  const {assets}=await native('read_asset_library',{projectId})
  const assetId=assets[0].id
  await click('关闭视觉资产')

  let boards=await native('read_visual_boards',scope)
  const node=boards.nodes.find(entry=>entry.title==='码头会面')
  assert.ok(node)
  function card(title,x,{pin=false,kind='shot',nodeId=null}={}){
    return {id:crypto.randomUUID(),x,y:24,width:196,height:132,
      assetId:pin?assetId:null,versionId:pin?versionId:null,nodeId,
      display:{kind,title,description:'画面 · '+title}}
  }
  const A=card('开场分镜',20)
  const B=card('留白分镜',230)
  const C=card('固定版本分镜',440,{pin:true,nodeId:node.id})
  const N=card('仅为笔记',650,{kind:'note'})
  const board={id:crypto.randomUUID(),workId,boardType:'storyboard',title:'组接合成板',
    view:{x:20,y:30,zoom:100},cards:[A,B,C,N],connections:[]}
  const saveBoard=async()=>{boards=await native('save_visual_board',{request:{
    ...context,board,expectedRevision:boards.revision,commandId:crypto.randomUUID(),
  }})}
  await saveBoard()
  await visual('视觉资产')
  await click('导入新版本')
  await click('导入文件')
  await page.locator('dialog.asset-dialog').waitFor({state:'detached'})
  assert.notEqual(await field('查看资产版本').inputValue(),versionId)
  await click('关闭视觉资产')
  await visual('镜头管理')
  await field('选择故事板分镜').selectOption(A.id)
  await click('从分镜建镜')
  await field('镜头名称').fill('保留的开场镜头')
  await field('台词').fill('开场对白。')
  await field('预计时长（秒）').fill('1.000')
  assert.equal(await button('批量从分镜建镜').isEnabled(),false)
  await click('保存镜头')
  await saved('已保存到作品')
  const before=await read()

  await click('批量从分镜建镜')
  await row(A.display.title).getByText(/已关联 1 条镜头，默认跳过。/).waitFor()
  assert.equal(await assembly.getByRole('checkbox',{name:'再建一条镜头 · 开场分镜',exact:true}).isChecked(),false)
  await row(C.display.title).getByText(node.title,{exact:true}).waitFor()
  await row(C.display.title).getByText(new RegExp('v1 · 可用')).waitFor()
  assert.equal(await list.getByText(N.display.title,{exact:true}).count(),0)
  assert.equal(await button('确认生成镜头草稿').isEnabled(),false)
  await pick(B.display.title).check()
  await pick(C.display.title).check()
  board.cards=[C,B,A,N]
  await saveBoard()
  await confirm()
  await assembly.getByRole('alert').filter({hasText:'故事板、卡片内容或顺序已更新'}).waitFor()
  assert.deepEqual((await read()).shots,before.shots)
  assert.equal((await read()).revision,before.revision)
  assert.equal(await button('确认生成镜头草稿').isEnabled(),false)

  await click('读取最新故事板')
  await row(B.display.title).waitFor()
  assert.equal(await pick(B.display.title).isChecked(),false)
  await pick(B.display.title).check()
  await pick(C.display.title).check()
  await confirm()
  await saved('已保存 2 条镜头草稿')
  let after=await read()
  assert.equal(after.revision,before.revision+1)
  assert.deepEqual(after.shots.map(shot=>shot.title),['保留的开场镜头',C.display.title,B.display.title])
  assert.deepEqual(after.shots[0],before.shots[0])
  assert.equal(after.shots[1].sourceItemId,C.id)
  assert.equal(after.shots[1].sourceBoardId,board.id)
  assert.equal(after.shots[1].nodeId,node.id)
  assert.deepEqual(after.shots[1].pins,[{assetId,versionId,usageRole:'画面参考'}])
  assert.equal(after.shots[2].nodeId,null)
  assert.deepEqual(after.shots[2].pins,[])
  for(const shot of after.shots.slice(1)){
    assert.equal(shot.productionStatus,'draft')
    assert.equal(shot.durationMs,null)
    assert.equal(shot.brief.dialogue,'')
  }

  await click('关闭镜头管理')
  await open()
  await visual('镜头管理')
  assert.deepEqual(await read(),after)
  await click('交付前检查')
  const preflight=page.getByRole('dialog',{name:'交付前检查',exact:true})
  const todo=preflight.getByRole('list',{name:'交付待办'}).locator(':scope > li')
  await todo.filter({hasText:C.display.title}).getByText('时长待定',{exact:true}).waitFor()
  await todo.filter({hasText:B.display.title}).getByText('缺固定素材',{exact:true}).waitFor()
  await preflight.getByText('已核验 1 / 1 项固定素材绑定的文件哈希',{exact:true}).waitFor()
  await click('定位镜头 · '+C.display.title)
  await field('预计时长（秒）').fill('1.250')
  await field('台词').fill('第二段对白。')
  await click('保存镜头')
  await saved('已保存到作品')
  await edit(B.display.title)
  await field('预计时长（秒）').fill('0.250')
  await click('保存镜头')
  await saved('已保存到作品')
  await click('导出对白字幕')
  const subtitle=page.getByRole('dialog',{name:'镜头对白字幕',exact:true})
  await subtitle.getByText('00:00:02,250 → 00:00:02,500',{exact:true}).waitFor()
  await click('选择文件夹并导出 SRT')
  const receipt=subtitle.getByText(/^已导出镜头对白字幕 · shot-dialogue-/)
  await receipt.waitFor()
  const name=(await receipt.innerText()).split(' · ').at(-1)
  const bytes=await native('reopen_shot_subtitles_fixture',{projectId,name})
  assert.equal(bytes,'1\n00:00:00,000 --> 00:00:01,000\n开场对白。\n\n2\n00:00:01,000 --> 00:00:02,250\n第二段对白。\n\n')
  await click('返回镜头表')

  const D=card('先行待加',20)
  const E=card('原图遗失',230,{pin:true})
  board.cards.push(D,E)
  await saveBoard()
  // Reopening the modal reads the latest board through the real native route.
  await click('批量从分镜建镜')
  await pick(D.display.title).check()
  await pick(E.display.title).check()
  after=await read()
  await native('test_lose_asset_fixture',{projectId,assetId,versionId})
  await confirm()
  await assembly.getByRole('alert').filter({hasText:'原图遗失 · 此卡片的固定图片版本已缺失或不可用。'}).waitFor()
  const rejected=await read()
  assert.equal(rejected.revision,after.revision)
  assert.deepEqual(rejected.shots,after.shots)
  assert.equal(await button('确认生成镜头草稿').isEnabled(),false)
  await click('返回镜头表')
},{
  testName:'shots::tests::assembly::chromium_board_assembly_transport',
  timeoutMs:40000,startupTimeoutMs:900000,
  expectedError:(command,code)=>command==='mutate_shot_list'&&/^(SHOT_ASSEMBLY_SOURCE_CHANGED|ASSET_FILE_MISSING):/.test(code),
})
