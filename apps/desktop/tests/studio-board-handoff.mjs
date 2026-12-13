import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {desktopSchema} from './development-lineage.mjs'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,schema,commands})=>{
  assert.equal(schema,desktopSchema)
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const click=name=>button(name).click()
  const exact=text=>page.getByText(text,{exact:true})
  const handoff=page.getByRole('dialog',{name:'图文分镜交付',exact:true})
  async function visual(name){
    await click('视觉')
    await page.getByRole('menuitem',{name,exact:true}).click()
  }
  async function importFile(trigger){
    await click(trigger)
    await click('导入文件')
    await page.locator('dialog.asset-dialog').waitFor({state:'detached'})
  }
  await visual('视觉资产')
  await importFile('导入素材')
  const original=await field('查看资产版本').inputValue()
  await importFile('导入新版本')
  assert.notEqual(await field('查看资产版本').inputValue(),original)
  await click('关闭视觉资产')

  await visual('镜头管理')
  await click('新建镜头')
  await field('镜头名称').fill('开场制作镜头')
  await field('预计时长（秒）').fill('1.250')
  await click('保存镜头')
  await button('选择镜头 · 开场制作镜头').waitFor()
  await click('关闭镜头管理')

  await visual('故事板')
  await click('新建故事板')
  await field('板名').fill('沿岸交付')
  await click('添加分镜')
  await field('卡片标题').fill('带图卡片')
  await field('图片版本').selectOption(original)
  await click('添加分镜')
  await field('卡片标题').fill('待补卡片')
  await click('前移卡片')
  await click('保存故事板')
  await exact('已保存到项目').waitFor()

  await click('图文分镜交付')
  await handoff.getByText(/待补卡片.*分镜尚未绑定图片/).waitFor()
  assert.equal(await button('选择文件夹并导出 HTML').isEnabled(),false)
  assert.equal(commands.filter(cmd=>cmd==='publish_board_handoff').length,0)
  await click('返回故事板')
  await click('序列卡片 · 待补卡片')
  await field('图片版本').selectOption(original)
  await click('保存故事板')
  await exact('已保存到项目').waitFor()
  await click('序列卡片 · 带图卡片')
  await click('镜头管理')
  await click('从分镜建镜')
  await field('镜头名称').fill('海岬制作镜头')
  await field('预计时长（秒）').fill('2.375')
  await field('画面内容').fill('示意动作 <script>合成</script> & 收束')
  await click('保存镜头')
  await button('选择镜头 · 海岬制作镜头').waitFor()
  await click('关闭镜头管理')

  await open()
  await visual('故事板')
  await click('图文分镜交付')
  const size=handoff.getByText('2 张已保存卡片 · 2 项图片已核验 · 0 项缺件',{exact:true})
  await size.waitFor()
  await click('选择文件夹并导出 HTML')
  const receipt=handoff.getByText(/^已导出图文分镜单 · storyboard-/)
  await receipt.waitFor()
  const name=(await receipt.innerText()).split(' · ').at(-1)
  const result=await page.evaluate(async name=>{
    const projects=await window.testCommand('list_projects',{})
    return window.testCommand('reopen_board_handoff_fixture',{projectId:projects.value[0].id,name})
  },name)
  assert.equal(result.error,undefined)
  const saved=result.value
  assert.ok(saved.includes('时码 00:00:01.250 → 00:00:03.625'))
  assert.ok(saved.includes('示意动作 &lt;script&gt;合成&lt;/script&gt; &amp; 收束'))
  assert.ok(!saved.includes('<script>'))
  assert.match(name,/^storyboard-[a-f0-9]{20}\.html$/)
  const browser=page.context().browser()
  assert.ok(browser)
  const isolatedContext=await browser.newContext({serviceWorkers:'block'})
  const offline=await isolatedContext.newPage()
  const origin='http://127.0.0.1:65117/'
  const requested=[]
  await offline.route('**/*',route=>{
    requested.push(route.request().url())
    return route.request().url()===origin?route.fulfill({contentType:'text/html',body:saved}):route.abort()
  })
  try{
    await offline.goto(origin)
    assert.deepEqual(await offline.locator('article h2').allTextContents(),['001 · 待补卡片','002 · 带图卡片'])
    const images=await offline.locator('article img').evaluateAll(async found=>{
      await Promise.all(found.map(image=>image.decode()))
      return found.map(image=>image.getAttribute('src'))
    })
    const expected='data:image/png;base64,'+readFileSync(new URL('./fixtures/shoreline-1.png',import.meta.url)).toString('base64')
    assert.deepEqual(images,[expected,expected])
    assert.deepEqual(requested,[origin])
  } finally {await isolatedContext.close()}
},{timeoutMs:30000})
