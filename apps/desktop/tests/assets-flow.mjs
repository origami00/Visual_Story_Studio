// The picker grants and project files below exist only in this synthetic browser fixture.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { deflateSync } from 'node:zlib'
import { chromium } from 'playwright'
import { createServer } from 'vite'

function chunk(type, data) {
  const tag = Buffer.from(type)
  let crc = 0xffffffff
  for (const byte of Buffer.concat([tag,data])) {
    crc ^= byte
    for (let bit=0;bit<8;bit++) crc=(crc>>>1)^((crc&1)?0xedb88320:0)
  }
  const end = Buffer.alloc(4), size = Buffer.alloc(4)
  end.writeUInt32BE((crc^0xffffffff)>>>0);size.writeUInt32BE(data.length)
  return Buffer.concat([size,tag,data,end])
}
function png(red,green,blue) {
  const width=48, height=32, header=Buffer.alloc(13), pixels=Buffer.alloc((width*3+1)*height)
  header.writeUInt32BE(width);header.writeUInt32BE(height,4);header[8]=8;header[9]=2
  for(let y=0;y<height;y++)for(let x=0;x<width;x++){
    const i=y*(width*3+1)+1+x*3
    pixels[i]=red+x*2;pixels[i+1]=green+y*2;pixels[i+2]=blue
  }
  return Buffer.concat([Buffer.from([137,80,78,71,13,10,26,10]),chunk('IHDR',header),chunk('IDAT',deflateSync(pixels)),chunk('IEND',Buffer.alloc(0))])
}
const tide = png(20,60,110), dusk=png(150,55,40), fog=png(35,100,80)
const library={revision:0,assets:[],versions:[],references:[],targets:[{id:'w',targetType:'work',title:'合成群岛'},
  {id:'d',targetType:'document',title:'航线记录'}]}
const grants=new Map(), receipts=new Map(), files=new Map(), status=new Map()
const previews=[]
let nextFile=null, failRead=false, lose=false, replayed=false, tokens=0, released=0
const snapshot=()=>structuredClone(library)
function select(name,bytes,mime='image/png',type='image'){nextFile={name,bytes,mime,type}}
const orphan=Buffer.from('synthetic interrupted deposit')
const orphanHash=createHash('sha256').update(orphan).digest('hex')
const orphanName='vss-'+orphanHash+'.bin'
let offline=false, sqlFailure=false, failedImport=null
function invoke(command,payload) {
  if(command==='list_asset_recovery_candidates'){
    assert.deepEqual(payload,{projectId:'synthetic-project'})
    return {candidates:offline?[{key:orphanName,size:orphan.length,mimeType:'application/octet-stream',sha256:orphanHash}]:[],rejected:1}
  }
  if(command==='select_asset_recovery_candidate'){
    assert.deepEqual(payload,{projectId:'synthetic-project',key:orphanName})
    assert.equal(offline,true)
    const file={name:orphanName,bytes:orphan,mime:'application/octet-stream',type:'attachment'}
    const token='grant-'+ ++tokens
    grants.set(token,file)
    return {token,name:file.name,size:file.bytes.length}
  }
  if(command==='read_asset_library'){
    assert.deepEqual(payload,{projectId:'synthetic-project'})
    if(failRead)throw Error('READ_FAILED')
    return snapshot()
  }
  if(command==='pick_asset_file'){
    assert.equal(payload.projectId,'synthetic-project')
    if(!nextFile)return null
    const token='grant-'+ ++tokens, file=nextFile
    nextFile=null;grants.set(token,file)
    return {token,name:file.name,size:file.bytes.length}
  }
  if(command==='release_asset_file'){
    grants.delete(payload.token);released++;return
  }
  if(command==='preview_asset_image'){
    assert.equal(payload.projectId,'synthetic-project')
    const version=library.versions.find(v=>v.assetId===payload.assetId && (payload.versionId?v.id===payload.versionId:v.current))
    assert.ok(version);assert.equal(version.mimeType,'image/png')
    if(version.availability!=='available')throw Error('ASSET_UNAVAILABLE')
    previews.push(version.id)
    return {assetId:version.assetId,versionId:version.id,mimeType:version.mimeType,width:48,height:32,
      bytesBase64:files.get(version.id).toString('base64')}
  }
  const req=payload.request
  if(command==='import_asset' && sqlFailure){
    sqlFailure=false;failedImport=structuredClone(req);throw Error('MIGRATION_SQL_FAILED')
  }
  if(command==='import_asset' && failedImport){assert.deepEqual(req,failedImport);failedImport=null;offline=false}
  assert.equal(req.projectId,'synthetic-project');assert.equal(req.documentId,'d')
  const known=receipts.get(req.commandId)
  if(known){
    assert.deepEqual(known.req,req);replayed=true;return {...snapshot(),...known.selected}
  }
  if(req.expectedRevision!==library.revision)throw Error('REVISION_CONFLICT')
  let selected={}
  if(command==='import_asset'){
    const file=grants.get(req.token)
    assert.ok(file,'The import must retain its picker grant')
    const hash=createHash('sha256').update(file.bytes).digest('hex')
    let version=library.versions.find(v=>v.sha256===hash && (!req.assetId || v.assetId===req.assetId))
    if(!version){
      const assetId=req.assetId || 'asset-'+(library.assets.length+1)
      const asset=library.assets.find(a=>a.id===assetId)
      const number=(asset?.version ?? 0)+1
      const createdAt=1760000000000+library.revision*1000
      version={id:assetId+'-'+number,assetId,version:number,sourceName:file.name,mimeType:file.mime,
        fileSize:file.bytes.length,sha256:hash,availability:'available',width:file.type==='image'?48:null,
        height:file.type==='image'?32:null,current:true,createdAt}
      library.versions.filter(v=>v.assetId===assetId).forEach(v=>{v.current=false})
      library.versions.push(version);files.set(version.id,file.bytes)
      const metadata={fileName:file.name,mimeType:file.mime,fileSize:file.bytes.length,assetType:file.type,sha256:hash,version:number,availability:'available'}
      if(asset)Object.assign(asset,metadata)
      else library.assets.push({id:assetId,title:file.name,description:'',createdAt,...metadata})
    }
    selected={selectedAssetId:version.assetId,selectedVersionId:version.id}
  }else{
    assert.equal(command,'mutate_asset_library')
    const action=req.action
    switch(action.kind){
      case 'updateAsset': Object.assign(library.assets.find(a=>a.id===action.id),{title:action.title,description:action.description});break
      case 'addReference':library.references.push(action.reference);break
      case 'removeReference':library.references=library.references.filter(r=>r.id!==action.id);break
      case 'verifyAsset':{
        const version=library.versions.find(v=>v.id===action.versionId)
        version.availability=status.get(version.id) || 'available'
        if(version.current)library.assets.find(a=>a.id===version.assetId).availability=version.availability
        break
      }
      default:throw Error('Unexpected action '+action.kind)
    }
  }
  library.revision++;receipts.set(req.commandId,{req:structuredClone(req),selected})
  if(lose){lose=false;throw Error('MIGRATION_COMMIT_UNKNOWN')}
  return {...snapshot(),...selected}
}

const server=await createServer({configFile:false,logLevel:'error',server:{host:'127.0.0.1',port:0,watch:null},
  plugins:[{name:'asset-entry',configureServer(vite){
    vite.middlewares.use('/asset-test',(_request,response)=>{
      response.setHeader('Content-Type','text/html; charset=utf-8')
      response.end('<!doctype html><html lang="zh-CN"><meta charset="utf-8"><div id="root"></div><script type="module" src="/tests/assets-fixture.tsx"></script></html>')
    })
  }}]})
let browser
try{
  await server.listen()
  browser=await chromium.launch({executablePath:process.env.CHROMIUM_PATH || '/usr/bin/chromium',headless:true})
  const page=await browser.newPage({viewport:{width:1140,height:780}})
  page.setDefaultTimeout(10000)
  const errors=[]
  page.on('pageerror',e=>errors.push(e.message))
  await page.exposeFunction('assetInvoke',(command,payload)=>{
    try{return {value:invoke(command,payload)}}catch(error){return {error:error.message}}
  })
  await page.addInitScript(()=>{
    window.__TAURI_INTERNALS__={invoke:async(command,payload)=>{
      const result=await window.assetInvoke(command,payload)
      if(result.error)throw result.error
      return result.value
    }}
  })
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const text=name=>page.getByText(name,{exact:true})
  const assetInfo=page.getByRole('complementary',{name:'资产详情'})
  const finish=async name=>{
    await button(name).click()
    await page.locator('dialog.asset-dialog').waitFor({state:'detached'})
    await page.locator('.studio[data-dirty=false]').waitFor()
  }
  async function imageSource(){
    const image=assetInfo.locator('img')
    await image.waitFor()
    await image.evaluate(async el=>{ await el.decode();if(el.naturalWidth!==48)throw Error('Incorrect raster dimensions') })
    return image.getAttribute('src')
  }
  await page.goto('http://127.0.0.1:'+server.httpServer.address().port+'/asset-test')
  await text('项目相册为空').waitFor()
  await button('导入素材').click()
  await page.locator('.studio[data-dirty=false]').waitFor()
  assert.equal(library.assets.length,0)
  select('合成岸线.png',tide)
  await button('导入素材').click()
  await page.getByRole('dialog',{name:'导入素材'}).waitFor()
  await button('取消').click()
  assert.equal(library.assets.length,0)
  select('合成岸线.png',tide)
  await button('导入素材').click()
  await finish('导入文件')
  const first=library.assets[0], firstVersion=library.versions[0]
  assert.equal(await imageSource(),'data:image/png;base64,'+tide.toString('base64'))
  select('合成岸线.png',dusk)
  await button('导入素材').click()
  await page.getByText('库中已有同名文件。',{exact:false}).waitFor()
  await finish('导入文件')
  assert.equal(library.assets.length,2);assert.equal(library.versions.length,2)
  select('别名.png',tide)
  await button('导入素材').click()
  await finish('导入文件')
  await text('已复用项目中的文件版本').waitFor()
  assert.equal(library.assets.length,2)
  assert.equal(await field('查看资产版本').inputValue(),firstVersion.id)
  select('修订版.png',fog)
  await button('导入新版本').click()
  assert.equal(await field('导入到').inputValue(),first.id)
  lose=true
  await button('导入文件').click()
  await button('核对并重试').waitFor()
  const committed=library.revision
  await finish('核对并重试')
  assert.equal(replayed,true);assert.equal(library.revision,committed);assert.equal(library.versions.length,3)
  assert.equal(await imageSource(),'data:image/png;base64,'+fog.toString('base64'))
  await field('查看资产版本').selectOption(firstVersion.id)
  assert.equal(await imageSource(),'data:image/png;base64,'+tide.toString('base64'))
  await button('编辑资产资料').click()
  await field('资产标题').fill('港口参考')
  await field('资料说明').fill('蓝色旧稿、绿色新版')
  await field('资产标题').press('Escape');await button('继续编辑').click()
  assert.equal(await field('资产标题').inputValue(),'港口参考')
  first.description='磁盘上的来源注记';library.revision++
  await button('保存').click()
  await button('对照磁盘版本').click()
  await text('磁盘上的来源注记').waitFor()
  await button('以此版本继续编辑').click()
  assert.equal(first.title,'合成岸线.png')
  await finish('保存')
  await button('引用 · 0').click()
  await button('添加引用').click()
  assert.equal(await field('引用目标').inputValue(),'w')
  await field('引用用途').fill('色彩研究')
  await finish('保存')
  await button('添加引用').click()
  await field('引用类型').selectOption('document')
  assert.equal(await field('引用目标').inputValue(),'d')
  await finish('保存')
  assert.deepEqual(library.references.map(r=>r.targetType),['work','document'])
  await button('解除引用 · 航线记录').click()
  await finish('确认解除')
  assert.equal(library.references.length,1);assert.equal(library.versions.length,3)
  await button('来源与版本').click()
  status.set(firstVersion.id,'hash_mismatch')
  await field('查看资产版本').selectOption(firstVersion.id)
  await button('核验文件').click()
  await text('核验结果 · 内容不匹配').waitFor()
  await assetInfo.locator('img').waitFor({state:'hidden'})
  assert.equal(first.availability,'available')
  status.set(firstVersion.id,'available')
  await button('核验文件').click()
  await text('核验结果 · 可用').waitFor()
  assert.equal(await imageSource(),'data:image/png;base64,'+tide.toString('base64'))
  select('合成笔记.txt',Buffer.from('合成附件'),'text/plain','attachment')
  await button('导入素材').click();await finish('导入文件')
  await assetInfo.getByText('text/plain',{exact:true}).waitFor()
  assert.equal(await assetInfo.locator('img,iframe,object,embed').count(),0)
  assert.ok(previews.every(id=>library.versions.find(v=>v.id===id).mimeType==='image/png'))
  await field('按使用情况筛选').selectOption('work')
  assert.equal(await page.locator('.asset-card').count(),1)
  await field('搜索资产').fill('找不到')
  await text('没有匹配的资产').waitFor()
  await button('清除筛选').click()
  failRead=true;await button('刷新资产库').click()
  await button('重试读取').waitFor()
  assert.equal(await button('导入素材').isDisabled(),true)
  failRead=false;await button('重试读取').click()
  await button('重试读取').waitFor({state:'hidden'})
  await page.setViewportSize({width:390,height:660})
  await field('选择资产').selectOption(first.id)
  await button('编辑资产资料').click()
  await field('资料说明').fill('窄屏修改')
  await finish('保存')
  await button('关闭视觉资产').click();await button('打开相册').click()
  await field('选择资产').selectOption(first.id)
  await assetInfo.getByText('窄屏修改',{exact:true}).waitFor()
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true)
  assert.deepEqual(await page.evaluate(()=>[localStorage.length,sessionStorage.length]),[0,0])
  offline=true
  await button('找回未登记素材').click()
  const recovery=page.getByRole('dialog',{name:'找回未登记素材'})
  await recovery.getByText(orphanHash,{exact:true}).waitFor()
  await recovery.getByText(/1 项未能通过/).waitFor()
  const beforeRecovery=library.revision
  await recovery.getByRole('button',{name:'选择此副本'}).click()
  await page.getByRole('dialog',{name:'导入素材'}).waitFor()
  assert.equal(library.revision,beforeRecovery)
  sqlFailure=true
  await button('导入文件').click()
  await button('核对并重试').waitFor()
  assert.equal(library.revision,beforeRecovery)
  await finish('核对并重试')
  assert.equal(library.revision,beforeRecovery+1)
  await button('找回未登记素材').click()
  await recovery.getByText('没有可登记的项目副本。').waitFor()
  await recovery.getByRole('button',{name:'关闭'}).click()
  assert.equal(grants.size,0);assert.equal(released,tokens);assert.deepEqual(errors,[])
  console.log('PASS asset album: cancel and release, raster decode, duplicate bytes, same-name variants, immutable versions, uncertain import retry, metadata conflict, typed links, integrity, inert attachment and narrow reopen')
}finally{
  if(browser)await browser.close()
  await server.close()
}
