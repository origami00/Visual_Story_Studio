import assert from 'node:assert/strict'
import { mkdir } from 'node:fs/promises'
import { build } from 'vite'
import { chromium } from 'playwright'

const { output }=await build({configFile:false,logLevel:'warn',envDir:false,publicDir:false,
  build:{write:false,cssCodeSplit:false,rolldownOptions:{input:'tests/maps-fixture.tsx',output:{format:'iife'}}}})
const css=output.find(file=>file.fileName.endsWith('.css')).source
const script=output.find(file=>file.type==='chunk'&&file.isEntry).code
const assets=new Map([
  ['/test',['text/html; charset=utf-8','<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="/app.css"><div id="root"></div><script src="/app.js"></script>']],
  ['/app.js',['text/javascript',script]],['/app.css',['text/css',css]],
])
const out=process.env.VSS_MAP_EVIDENCE
if(out)await mkdir(out,{recursive:true})
const browser=await chromium.launch({headless:true,executablePath:process.env.VSS_MAP_BROWSER})
const errors=[]
async function tab(viewport,query='') {
  const page=await browser.newPage({viewport,serviceWorkers:'block'})
  page.on('pageerror',e=>errors.push(e.message))
  page.setDefaultTimeout(12000)
  await page.route('**/*',route=>{
    const url=new URL(route.request().url())
    const file=url.origin==='http://127.0.0.1:5174'&&assets.get(url.pathname)
    return file?route.fulfill({contentType:file[0],body:file[1]}):route.abort()
  })
  await page.goto('http://127.0.0.1:5174/test'+query)
  return page
}
try {
  const page=await tab({width:1280,height:800})
  const button=name=>page.getByRole('button',{name,exact:true})
  const label=name=>page.getByLabel(name,{exact:true})
  const state=()=>page.evaluate(()=>window.mapTest.snapshot())
  const key=fn=>page.evaluate(method=>window.mapTest[method](),fn)
  const shot=async name=>{if(out)await page.screenshot({path:out+'/'+name+'.png',animations:'disabled'})}
  await page.getByText('项目还没有地图',{exact:true}).waitFor()
  await shot('empty')
  await button('新建地图').click()
  assert.equal((await state()).guarded,true)
  await label('地图名称').fill('潮岬考察图')
  await label('地图所属世界').selectOption('harbor')
  await label('设定引用').selectOption('bridge')
  await label('固定图片版本').selectOption('original')
  await page.getByAltText('所选地图图片').waitFor()
  await button('创建地图').click()
  await page.getByAltText('潮岬考察图 图面').waitFor()
  assert.equal((await state()).data.maps[0].assetVersionId,'original')
  await button('放大地图').click()
  await page.getByText('125%',{exact:true}).waitFor()
  await button('适应地图').click()
  await page.getByText('100%',{exact:true}).waitFor()
  await page.getByRole('group',{name:'潮岬考察图 图面'}).focus()
  await page.keyboard.press('ArrowRight')
  console.log('PASS create, actual raster preview, zoom and keyboard pan')

  await button('新建图层').click()
  await label('图层名称').fill('近海航路')
  await button('保存图层').click()
  await button('上移图层 近海航路').click()
  await page.waitForFunction(()=>window.mapTest.snapshot().data.layers[0].name==='近海航路')
  await button('点标注').click()
  await label('标注名称').fill('灯塔')
  await label('设定引用').selectOption('bridge')
  await label('坐标 X').fill('0.34');await label('坐标 Y').fill('0.37')
  await button('设定坐标').click()
  await key('delayed')
  const before=(await state()).calls
  await page.getByRole('form',{name:'编辑标注'}).evaluate(form=>{form.requestSubmit();form.requestSubmit()})
  assert.equal((await state()).calls,before+1)
  assert.equal(await button('返回写作').isDisabled(),true)
  await key('release')
  await button('灯塔 点').waitFor()
  assert.deepEqual((await state()).data.markers[0].vertices,[[.34,.37]])
  for(const item of [{kind:'路线标注',name:'航路',points:[[.36,.4],[.63,.44]]},
    {kind:'区域标注',name:'离岸浅滩',points:[[.53,.65],[.67,.67],[.61,.79]]}]) {
    await button(item.kind).click()
    await label('标注名称').fill(item.name)
    const bounds=await page.getByAltText('潮岬考察图 图面').boundingBox()
    for(const [x,y] of item.points) await page.mouse.click(bounds.x+bounds.width*x,bounds.y+bounds.height*y)
    await button('保存标注').click()
    await label('标注名称').waitFor({state:'detached'})
  }
  assert.equal((await state()).data.markers.length,3)
  await button('显示图层 近海航路').click()
  await page.waitForFunction(()=>!window.mapTest.snapshot().data.layers[0].visible)
  await button('显示图层 近海航路').click()
  await page.waitForFunction(()=>window.mapTest.snapshot().data.layers[0].visible)
  await shot('wide')
  console.log('PASS named layers and ordering, marker drawing, worldbook link, duplicate submit and guarded close')

  await page.setViewportSize({width:620,height:585})
  await page.locator('.studio').evaluate(e=>{e.dataset.theme='light'})
  await shot('narrow')
  assert.equal(await page.locator('.map-workspace').evaluate(e=>e.scrollWidth<=e.clientWidth+1),true)
  await button('换图').click()
  await button('导入图片').click()
  await page.getByAltText('新图校准').waitFor()
  await button('保留归一化坐标').click()
  assert.equal(await button('确认换图').isDisabled(),true)
  await button('预览校准').click()
  await page.getByText('已核对 3 个标注',{exact:true}).waitFor()
  await shot('calibration')
  await button('确认换图').click()
  await page.getByAltText('潮岬考察图 图面').waitFor()
  assert.equal((await state()).data.maps[0].assetVersionId,'imported')
  assert.equal((await state()).guarded,false)
  await button('返回写作').click()
  assert.equal((await state()).closes,1)
  console.log('PASS narrow light layout, reusable image import, preview gate and confirmed replacement')

  const damaged=await tab({width:1100,height:780},'?truncated')
  const create=damaged.getByRole('button',{name:'创建地图',exact:true})
  await damaged.getByRole('button',{name:'新建地图',exact:true}).click()
  await damaged.getByLabel('地图名称',{exact:true}).fill('损坏底图')
  const source=damaged.getByLabel('固定图片版本',{exact:true})
  await source.selectOption('original')
  await damaged.getByText('此版本图片暂不可读。',{exact:false}).waitFor()
  assert.ok(await create.isDisabled())
  assert.equal(await damaged.evaluate(()=>window.mapTest.snapshot().calls),0)
  await source.selectOption({index:2})
  await damaged.getByAltText('所选地图图片').waitFor()
  assert.ok(await create.isEnabled())
  await source.selectOption('original')
  await damaged.getByText('此版本图片暂不可读。',{exact:false}).waitFor()
  assert.ok(await create.isDisabled())
  console.log('PASS undecodable PNG never admits a map or reuses a previous preview')

  const loading=await tab({width:1280,height:800},'?loading')
  await loading.getByText('正在读取项目地图…',{exact:true}).waitFor()
  if(out)await loading.screenshot({path:out+'/loading.png'})
  const partial=await tab({width:620,height:585},'?partial&broken&light')
  await partial.getByText('此版本图片暂不可读。',{exact:false}).waitFor()
  assert.equal(await partial.getByRole('button',{name:'点标注',exact:true}).isDisabled(),true)
  if(out)await partial.screenshot({path:out+'/partial.png'})
  const readonly=await tab({width:620,height:585},'?readonly&light')
  await readonly.getByText('打开一份作品正文后可以编辑地图。',{exact:true}).waitFor()
  assert.equal(await readonly.getByRole('button',{name:'新建地图',exact:true}).isDisabled(),true)
  if(out)await readonly.screenshot({path:out+'/readonly.png'})
  assert.deepEqual(errors,[])
  console.log('PASS unavailable raster and project-only read visibility')
}finally {
  await browser.close()
}
