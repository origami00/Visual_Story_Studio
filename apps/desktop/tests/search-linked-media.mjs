import assert from 'node:assert/strict'
import {randomUUID as id} from 'node:crypto'
import {runStudio} from './studio-native.mjs'

await runStudio(async({page,open,request})=>{
  const run=async(command,args)=>{const reply=await request(command,args);assert.ok(!reply.error,command+' '+reply.error);return reply.value}
  const [{id:projectId}]=await run('list_projects',{})
  const doc=(await run('worldbook_directory',{projectId})).targets.find(t=>t.type==='document')
  const documentId=doc.id,workId=doc.workId,scope={projectId,documentId}
  const eventId=id()
  const event=await run('read_event_graph',{projectId})
  await run('mutate_event_graph',{request:{...scope,expectedRevision:event.revision,commandId:id(),
    action:{kind:'putEvent',event:{id:eventId,title:'潮尺入册',description:'登记一枚潮尺',eventCategory:'测绘',importance:3,narrativeFunctions:[]}}}})
  let library=await run('read_asset_library',{projectId})
  async function importFile(assetId=null){
    const {token}=await run('pick_asset_file',{projectId})
    library=await run('import_asset',{request:{...scope,expectedRevision:library.revision,commandId:id(),token,assetId}})
    return {assetId:library.selectedAssetId,assetVersionId:library.selectedVersionId}
  }
  async function assetEdit(action){
    library=await run('mutate_asset_library',{request:{...scope,expectedRevision:library.revision,commandId:id(),action}})
  }
  const original=await importFile()
  await assetEdit({kind:'updateAsset',id:original.assetId,title:'北湾采样图',description:'图上有蓝印'})
  const latest=await importFile(original.assetId)
  assert.notEqual(original.assetVersionId,latest.assetVersionId)
  let maps=await run('image_map_directory',{projectId})
  async function mapEdit(edit){
    const response=await run('image_map_commit',{documentId,request:{projectId,workId,snapshot:maps.snapshot,commandId:id(),edit}})
    maps=response.data
    return response.receipt.recordId
  }
  const map=await mapEdit({kind:'createMap',fields:{name:'北湾底图',description:'',worldId:null,loreEntityId:null},image:latest})
  const layer=maps.layers.find(l=>l.mapId===map)
  const marker=await mapEdit({kind:'saveMarker',mapId:map,markerId:null,fields:{name:'双桩浮标',note:'🌊 碑旁蓝点',geometryKind:'point',vertices:[[.4,.6]],layerId:layer.id,loreEntityId:null}})
  await mapEdit({kind:'linkMarker',mapId:map,markerId:marker,target:{targetType:'storyEvent',targetId:eventId,targetRevision:1,usageRole:'采样点'}})
  const board=id(),card=id()
  const boards=await run('read_visual_boards',{projectId,workId})
  await run('save_visual_board',{request:{...scope,workId,expectedRevision:boards.revision,commandId:id(),board:{id:board,title:'北湾取景',workId,boardType:'storyboard',view:{x:0,y:0,zoom:100},connections:[],
    cards:[{id:card,x:40,y:40,width:196,height:132,nodeId:null,assetId:latest.assetId,versionId:latest.assetVersionId,display:{kind:'shot',title:'手写尺面',description:'🌊 近景辨字'}}]}}})
  async function storyLink(targetType,targetId,query,usageRole){
    const found=await run('asset_link_targets',{request:{...scope,targetType,query}})
    const target=found.items.find(t=>t.id===targetId)
    assert.ok(target)
    await assetEdit({kind:'addReference',reference:{id:id(),assetId:original.assetId,versionId:original.assetVersionId,
      targetType,targetId,targetRevision:target.revision,usageRole}})
  }
  await storyLink('storyEvent',eventId,'潮尺入册','旧版图证')
  await storyLink('boardItem',card,'手写尺面','取景依据')
  const button=name=>page.getByRole('button',{name,exact:true})
  const panel=page.locator('dialog.studio-search-dialog')
  const detail=panel.getByRole('complementary',{name:'命中上下文与引用'})
  async function search(text,kind,semantic=false){
    if(!await panel.isVisible()){
      await button('视图').click()
      await page.getByRole('menuitem',{name:semantic?'跨作品与世界关系检索':'项目搜索与引用',exact:true}).click()
    }
    await panel.getByLabel('查找文字').fill(text)
    await panel.getByLabel('类型',{exact:true}).selectOption(kind)
    await button('搜索').click()
    await panel.getByRole('list',{name:'搜索结果'}).waitFor()
  }
  const choose=async text=>{
    await panel.getByRole('list',{name:'搜索结果'}).getByRole('button').filter({hasText:text}).click()
    await detail.waitFor()
  }
  // The marker uses v2 as its background. The event explicitly cites the older v1.
  await search('双桩浮标','assetVersion',true)
  await choose('北湾采样图 · v1')
  const path=detail.getByLabel('匹配路径')
  await path.getByText('标记引用事件 → 潮尺入册',{exact:true}).waitFor()
  await path.getByText('事件关联固定素材 → 北湾采样图 · v1',{exact:true}).waitFor()
  await button('打开关系目标').click()
  await page.locator('[data-entity-kind="assetVersion"][data-entity-id="'+original.assetVersionId+'"][data-search-located="true"]').waitFor()
  await button('关闭视觉资产').click()
  await open()
  await search('碑旁蓝点','mapMarker')
  await choose('双桩浮标')
  await button('打开准确命中').click()
  await page.waitForFunction(()=>window.getSelection()?.toString()==='碑旁蓝点')
  assert.equal(await page.locator('[data-entity-kind="mapMarker"]').getAttribute('data-entity-id'),marker)
  await button('返回写作').click()
  await search('北湾采样图','assetVersion')
  await choose('北湾采样图 · v2')
  await detail.getByRole('button',{name:'使用此主图的故事板卡片 · 手写尺面',exact:true}).click()
  await page.locator('[data-entity-kind="boardCard"][data-entity-id="'+card+'"][data-search-located="true"]').waitFor()
  await button('关闭视觉故事板').click()
  await search('近景辨字','boardCard')
  await choose('手写尺面')
  await button('打开准确命中').click()
  const text=page.locator('[data-entity-kind="boardCard"][data-entity-id="'+card+'"] textarea')
  await text.waitFor()
  await page.waitForFunction(()=>{const f=document.activeElement;return f instanceof HTMLTextAreaElement&&f.value.slice(f.selectionStart,f.selectionEnd)==='近景辨字'})
  await text.fill('未保存的导演备注')
  await button('关闭视觉故事板').click()
  await button('继续编辑').click()
  assert.equal(await text.inputValue(),'未保存的导演备注')
  await button('关闭视觉故事板').click()
  await button('放弃并关闭').click()
  await search('双桩浮标','assetVersion',true)
  await choose('北湾采样图 · v1')
  const actualLink=maps.storyLinks.find(l=>l.markerId===marker&&l.targetId===eventId)
  assert.ok(actualLink)
  await mapEdit({kind:'unlinkMarker',mapId:map,markerId:marker,linkId:actualLink.id})
  await button('打开关系目标').click()
  await panel.getByRole('alert').waitFor()
  assert.equal(await page.locator('.asset-inspector').count(),0)

},{expectedError:(cmd,error)=>cmd==='project_search_resolve'&&error==='SEARCH_STALE',timeoutMs:20000})
