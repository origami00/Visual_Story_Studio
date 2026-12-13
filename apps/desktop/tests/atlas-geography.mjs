import assert from 'node:assert/strict'

// Run against the original pinned shoreline image inside the normal Studio workspace.
export async function comparePersistedGeography({page,open,visual,click,field,check,commands}){
  await click('关闭视觉资产')
  await visual('地理图集')
  const frame=page.getByAltText('岬角测绘 图面')
  await check(frame,1)
  async function draw(type,name,points){
    await click(type)
    await field('地理对象名称').fill(name)
    for(const [x,y] of points){
      await field('顶点 X').fill(String(x))
      await field('顶点 Y').fill(String(y))
      await click('添加顶点')
    }
    await click('保存地理对象')
    await page.locator('.atlas-details strong').filter({hasText:name}).waitFor()
  }
  await draw('地形区','潮间平原',[[.05,.05],[.95,.05],[.95,.95],[.05,.95]])
  await draw('边界线','港区边界',[[.25,.1],[.25,.9]])
  await draw('河流','支流水道',[[.1,.5],[.9,.5]])
  await draw('道路','海堤道路',[[.5,.2],[.5,.8]])
  await draw('海岸线','东岸轮廓',[[.92,.5],[.92,.75]])

  await click('返回写作')
  await open()
  await visual('地理图集')
  await check(frame,1)
  await page.locator('.map-marker-row').filter({hasText:'支流水道'}).click()
  await field('定位对象顶点').selectOption('1')
  await click('在图面定位顶点 2')
  assert.match(await page.locator('.atlas-position').textContent(),/X 0\.900000 · Y 0\.500000/)
  const before=commands.filter(c=>c==='atlas_commit').length
  await page.getByText('跨对象空间分析',{exact:true}).click()
  const other=field('空间比较对象')
  await other.selectOption({label:'海堤道路 · 道路'})
  await page.getByRole('heading',{name:'轮廓相交'}).waitFor()
  await click('在图面定位交点 1')
  assert.match(await page.locator('.atlas-position').textContent(),/X 0\.500000 · Y 0\.500000/)
  assert.match(await page.locator('.map-zoom').innerText(),/200%/)
  await other.selectOption({label:'东岸轮廓 · 海岸线'})
  await page.getByRole('heading',{name:'对象分离'}).waitFor()
  const ends=page.getByLabel('端点连续性诊断')
  assert.match(await ends.innerText(),/近接，有间隙 · 0\.96 像素/)
  await field('端点近接阈值').fill('0.5')
  assert.match(await ends.innerText(),/未相接 · 0\.96 像素/)
  await click('在图面定位比较对象最近点')
  assert.match(await page.locator('.atlas-position').innerText(),/X 0\.920000 · Y 0\.500000/)
  await other.selectOption({label:'潮间平原 · 地形区'})
  await page.getByRole('heading',{name:'当前对象位于比较对象内'}).waitFor()
  await other.selectOption({label:'港区边界 · 边界线'})
  await page.getByRole('heading',{name:'轮廓相交'}).waitFor()
  await click('在图面定位交点 1')
  assert.match(await page.locator('.atlas-position').innerText(),/X 0\.250000 · Y 0\.500000/)
  assert.equal(commands.filter(c=>c==='atlas_commit').length,before)
  await click('返回写作')
}
