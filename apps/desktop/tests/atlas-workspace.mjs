import assert from 'node:assert/strict'
import { mkdir } from 'node:fs/promises'
import { build } from 'vite'
import { chromium } from 'playwright'

const { output }=await build({configFile:false,logLevel:'warn',envDir:false,publicDir:false,
  build:{write:false,cssCodeSplit:false,rolldownOptions:{input:'tests/atlas-fixture.tsx',output:{format:'iife'}}}})
const css=output.find(file=>file.fileName.endsWith('.css')).source
const script=output.find(file=>file.type==='chunk'&&file.isEntry).code
const assets=new Map([
  ['/test',['text/html; charset=utf-8','<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="/app.css"><div id="root"></div><script src="/app.js"></script>']],
  ['/app.js',['text/javascript',script]],['/app.css',['text/css',css]],
])
const out=process.env.VSS_ATLAS_EVIDENCE
if(out)await mkdir(out,{recursive:true})
const browser=await chromium.launch({headless:true,executablePath:process.env.VSS_MAP_BROWSER})
const errors=[]
try{
  const page=await browser.newPage({viewport:{width:1280,height:800},serviceWorkers:'block'})
  page.on('pageerror',e=>errors.push(e.message))
  page.setDefaultTimeout(12000)
  await page.route('**/*',route=>{
    const url=new URL(route.request().url())
    const file=url.origin==='http://127.0.0.1:5176'&&assets.get(url.pathname)
    return file?route.fulfill({contentType:file[0],body:file[1]}):route.abort()
  })
  await page.goto('http://127.0.0.1:5176/test')
  const button=name=>page.getByRole('button',{name,exact:true})
  const label=name=>page.getByLabel(name,{exact:true})
  const state=()=>page.evaluate(()=>window.atlasTest())
  const shot=async name=>{if(out)await page.screenshot({path:out+'/'+name+'.png',animations:'disabled'})}
  await page.getByText('项目还没有高级图册',{exact:true}).waitFor()
  await button('新建图册').click()
  await page.getByAltText('图册来源图片').waitFor()
  await label('图册名称').fill('旧港地形研究')
  await button('创建图册').click()
  await page.getByAltText('旧港地形研究 图面').waitFor()
  await button('岛屿').click()
  await label('地理对象名称').fill('北岸外岛')
  await label('地理设定关联').selectOption('harbor')
  const bounds=await page.getByAltText('旧港地形研究 图面').boundingBox()
  for(const [x,y] of [[.46,.32],[.68,.34],[.72,.48],[.48,.51]]) await page.mouse.click(bounds.x+bounds.width*x,bounds.y+bounds.height*y)
  assert.equal((await state()).guard,true)
  assert.equal(await button('返回写作').isDisabled(),true)
  await button('保存地理对象').click()
  await page.getByText('占图面面积',{exact:true}).waitFor()
  const original=(await state()).state.features[0]
  assert.equal(original.vertices.length,4)
  assert.equal(original.loreEntityId,'harbor')
  await button('编辑地理对象').click()
  await button('选择顶点 1').click()
  await label('顶点 X').fill('0.42')
  await label('顶点 Y').fill('0.30')
  await button('调整顶点').click()
  await button('保存地理对象').click()
  await page.getByText('版本记录',{exact:true}).click()
  await button('预览恢复版本 1').click()
  await button('确认恢复几何').click()
  await page.waitForFunction(()=>window.atlasTest().state.features[0].revision===3)
  assert.deepEqual((await state()).state.features[0].vertices,original.vertices)
  await shot('atlas-wide')
  console.log('PASS image-backed vector creation, precise vertex moves, geometry metrics and explicit historical restore')

  await button('生成地理对象').click()
  await label('地图生成种子').fill('secondary-27')
  await label('生成对象名称前缀').fill('潮汐滩')
  await label('生成地理类型').selectOption('lake')
  await label('生成数量').fill('2')
  await button('生成预览').click()
  await page.getByText('已预览 2 个未保存对象',{exact:true}).waitFor()
  assert.equal((await state()).state.features.length,1)
  await page.setViewportSize({width:620,height:585})
  await page.locator('.studio').evaluate(el=>{el.dataset.theme='light'})
  await shot('atlas-narrow-preview')
  assert.equal(await page.locator('.atlas-workspace').evaluate(el=>el.scrollWidth<=el.clientWidth+1),true)
  const calls=(await state()).submissions
  await button('确认生成').click()
  await page.waitForFunction(()=>window.atlasTest().state.features.length===3 && !window.atlasTest().guard)
  assert.equal((await state()).submissions,calls+1)
  await label('筛选地理类型').selectOption('lake')
  assert.equal(await page.locator('.map-marker-row').count(),2)
  await button('返回写作').click()
  assert.equal((await state()).canClose,1)
  assert.deepEqual(errors,[])
  console.log('PASS seeded preview does not mutate; explicit confirmation is one request and remains usable at narrow width')
}finally{
  await browser.close()
}
