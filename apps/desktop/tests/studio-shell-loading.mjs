import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

// Only module delivery is interrupted. All reads and saves reach the Rust
// service. No synthetic history replies or prepopulated revision identifiers.
await runStudio(async({page,open,commands})=>{
  const test=id=>page.getByTestId(id)
  const role=(role,name,where=page)=>where.getByRole(role,{name,exact:true})
  const lazy=/\/(LayoutTemplateDialog|HistoryCompare)\.tsx(?:\?|$)/
  const resources=()=>page.evaluate(()=>performance.getEntriesByType('resource').map(e=>e.name))
  const prose=page.locator('textarea.prose')
  const draft='港'.repeat(4095)+'🌌\n港口已封。'
  const later=draft+'\n钟楼里亮起了灯。'
  const save=async text=>{
    await prose.fill(text)
    await prose.press('Control+s')
    await page.getByText('已保存',{exact:true}).first().waitFor()
  }
  assert.deepEqual((await resources()).filter(url=>lazy.test(url)),[])
  await save(draft)
  await page.route(/\/LayoutTemplateDialog\.tsx(?:\?|$)/,route=>route.abort('failed'),{times:1})
  await role('button','布局模板').first().click()
  const unavailable=role('dialog','工具未能打开')
  await unavailable.getByRole('alert').filter({hasText:'布局模板'}).waitFor()
  await role('button','返回写作区',unavailable).click()
  await unavailable.waitFor({state:'detached'})
  assert.equal(await prose.inputValue(),draft)
  const history=async()=>{
    if(!await test('history-pane').isVisible())await test('open-history').click()
    await test('history-pane').waitFor()
  }
  const name='第一稿核对'
  await history()
  await test('history-name').click()
  await test('name-input').fill(name)
  await test('history-confirm').click()
  await test('history-dialog').waitFor({state:'detached'})
  const examine=async()=>{
    await history()
    await test('history-filter').selectOption('manual')
    await test('history-row').filter({hasText:name}).click()
    await test('history-preview').filter({hasText:'港口已封。'}).waitFor()
    await test('history-compare-open').click()
  }
  await save(later)
  await page.route(/\/HistoryCompare\.tsx(?:\?|$)/,route=>route.abort('failed'),{times:1})
  await examine()
  const dialog=role('dialog','版本对比')
  await dialog.getByRole('alert').filter({hasText:'未标记差异'}).waitFor()
  assert.equal(await dialog.locator('.hc-original').count(),2)
  for(const [i,text] of [draft,later].entries()){
    const side=dialog.locator('.hc-original').nth(i)
    const first=await side.locator('pre').textContent()
    assert.equal(first,'港'.repeat(4095))
    await side.getByRole('button',{name:/下一页$/}).click()
    assert.equal(first+await side.locator('pre').textContent(),text)
  }
  await role('button','关闭对话框',dialog).click()
  await dialog.waitFor({state:'detached'})
  assert.equal(await prose.inputValue(),later)
  await open()
  assert.equal(await prose.inputValue(),later)
  await role('button','布局模板').first().click()
  const templates=role('dialog','布局模板')
  await role('button','关闭布局模板',templates).click()
  await templates.waitFor({state:'detached'})
  await examine()
  await dialog.getByTestId('history-compare-left').waitFor()
  await role('button','下一处差异',dialog).click()
  await role('button','关闭对话框',dialog).click()
  assert.equal(commands.filter(c=>c==='name_version').length,1)
  assert.ok(!commands.includes('restore_version'))
  assert.equal(await prose.inputValue(),later)
},{timeoutMs:18000,startupTimeoutMs:900000})
