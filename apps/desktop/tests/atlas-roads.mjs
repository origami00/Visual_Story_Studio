import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {runStudio} from './studio-native.mjs'

await runStudio(async({page,open,request,commands})=>{
  const run=async(cmd,args)=>{const response=await request(cmd,args);assert.ok(!response.error,cmd+' '+response.error);return response.value}
  const [{id:projectId}]=await run('list_projects',{})
  const doc=(await run('worldbook_directory',{projectId})).targets.find(t=>t.type==='document')
  const documentId=doc.id,workId=doc.workId
  let library=await run('read_asset_library',{projectId})
  async function importImage(assetId=null){
    const {token}=await run('pick_asset_file',{projectId})
    library=await run('import_asset',{request:{projectId,documentId,expectedRevision:library.revision,commandId:randomUUID(),token,assetId}})
    return {assetId:library.selectedAssetId,assetVersionId:library.selectedVersionId}
  }
  const image=await importImage()
  const {width,height}=await run('preview_asset_image',{projectId,assetId:image.assetId,versionId:image.assetVersionId})
  async function mapEdit(edit){
    const {snapshot}=await run('image_map_directory',{projectId})
    return (await run('image_map_commit',{documentId,request:{projectId,workId,snapshot,commandId:randomUUID(),edit}})).receipt.recordId
  }
  const mapId=await mapEdit({kind:'createMap',fields:{name:'渡桥详图',description:'',worldId:null,loreEntityId:null},image})
  const directory=()=>run('atlas_directory',{projectId})
  async function atlasEdit(edit){
    const {snapshot}=await directory()
    return (await run('atlas_commit',{documentId,request:{projectId,workId,snapshot,commandId:randomUUID(),edit}})).receipt.recordId
  }
  const atlasId=await atlasEdit({kind:'createAtlas',name:'渡桥路网',mapId})
  const save=(name,vertices,featureId=null)=>atlasEdit({kind:'saveFeature',atlasId,featureId,fields:{featureType:'road',name,description:'',vertices,loreEntityId:null}})
  const source=[.1,.2],join=[.4,.2],finish=[.4,.7],islandPoints=[[.27,.05],[.27,.95]]
  const trunk=await save('码头街',[source,join,[.85,.2]])
  const detour=await save('绕堤道',[source,[.1,.9],finish])
  const island=await save('过街高架',islandPoints)
  const button=name=>page.getByRole('button',{name,exact:true})
  const click=name=>button(name).click()
  const field=name=>page.getByLabel(name,{exact:true})
  const row=name=>page.locator('.map-marker-row').filter({hasText:name})
  const panel=page.getByText('道路路径与连通性',{exact:true})
  const result=page.getByRole('region',{name:'最短路径结果'}),highlight=field('图面路径高亮')
  const groups=page.getByRole('region',{name:'道路连通组'})
  const cost=(.3*width+.5*height).toFixed(2)
  const commits=()=>commands.filter(c=>c==='atlas_commit').length
  async function visit(){
    await click('视觉');await page.getByRole('menuitem',{name:'地理图集',exact:true}).click()
    await page.getByAltText('渡桥路网 图面').waitFor()
  }
  async function select(from,index,to,end){
    if(!await field('起点道路').isVisible())await panel.click()
    await field('起点道路').selectOption(from);await field('起点顶点').selectOption(String(index))
    await field('终点道路').selectOption(to);await field('终点顶点').selectOption(String(end))
    await click('计算沿路最短路径')
  }
  await visit()
  await click('道路');await field('地理对象名称').fill('短桥道')
  for(const [x,y] of [finish,join]){
    await field('顶点 X').fill(String(x));await field('顶点 Y').fill(String(y));await click('添加顶点')
  }
  await click('保存地理对象');await row('短桥道').waitFor()
  const bridge=(await directory()).features.find(f=>f.name==='短桥道').id
  let before=commits()
  await select(trunk,0,bridge,0)
  await result.getByText('2 段 · '+cost+' 底图像素',{exact:true}).waitFor()
  assert.match(await result.innerText(),/短桥道 · v1 · 顶点 2 → 1/)
  await highlight.waitFor();assert.equal(await highlight.innerText(),'路径高亮 · 2 段')
  await groups.getByRole('heading',{name:'2 个连通组'}).waitFor()
  await click('定位路径第 2 段起点')
  await page.getByText('路径第 2 段起点 · X 0.400000 · Y 0.200000',{exact:true}).waitFor()
  assert.equal(await row('短桥道').getAttribute('aria-pressed'),'true')
  await click('放大地图')
  assert.match(await result.innerText(),new RegExp(cost.replace('.','\\.')+' 底图像素'))
  await select(trunk,0,island,1)
  await page.getByText(/两点分属不同连通组/).waitFor()
  assert.equal(await highlight.count(),0)
  const alone=groups.locator('details').filter({hasText:'过街高架'});await alone.locator('summary').click()
  await alone.getByRole('button',{name:'定位连通组道路 过街高架'}).click()
  await page.getByText('道路来源 · X 0.270000 · Y 0.050000',{exact:true}).waitFor()
  assert.equal(commits(),before)

  await row('短桥道').click();await click('编辑地理对象');await click('选择顶点 2')
  await field('顶点 X').fill('0.45');await click('调整顶点')
  assert.equal(await panel.count(),0);assert.equal(await button('返回写作').isEnabled(),false)
  await click('撤销顶点修改');assert.equal(await field('顶点 X').inputValue(),'0.4')
  await field('顶点 X').fill('0.45');await click('调整顶点');await click('保存地理对象')
  await row('短桥道').waitFor();await select(trunk,0,bridge,0)
  await result.getByText(/绕堤道 · v1 · 顶点 1 → 2/).waitFor()
  assert.doesNotMatch(await result.innerText(),/短桥道 · v/)
  await row('短桥道').click();await page.getByText('版本记录',{exact:true}).click()
  await click('预览恢复版本 1');await click('确认恢复几何');await row('短桥道').waitFor()
  await click('返回写作');await open();await visit()
  await select(trunk,0,bridge,0)
  await result.getByText('2 段 · '+cost+' 底图像素',{exact:true}).waitFor()
  await result.getByText(/短桥道 · v3 · 顶点 2 → 1/).waitFor()
  const persisted=await directory()
  assert.deepEqual(persisted.features.find(f=>f.id===bridge).vertices,[finish,join])
  assert.equal(persisted.features.find(f=>f.id===bridge).revision,3)
  assert.ok(persisted.features.some(f=>f.id===detour))

  // The route read on screen must not locate a now obsolete road or frame.
  await save('高架修订',islandPoints,island)
  await click('定位路径终点')
  await page.getByRole('alert').getByText(/已保存的道路或底图已更新/).waitFor()
  assert.equal(await highlight.count(),0)
  await select(trunk,0,bridge,0);await result.waitFor()
  const newer=await importImage(image.assetId)
  assert.notEqual(image.assetVersionId,newer.assetVersionId)
  await mapEdit({kind:'replaceImage',mapId,image:newer,calibration:{kind:'keep'}})
  before=commits();await click('定位路径终点')
  await page.getByText(/项目地图已换图/).waitFor()
  await panel.click();await page.getByText(/请选择固定到当前图片版本的图册重新分析/).waitFor()
  assert.equal(await highlight.count(),0);assert.equal(await button('计算沿路最短路径').count(),0)
  assert.equal(commits(),before)
},{timeoutMs:40000,startupTimeoutMs:900000})
