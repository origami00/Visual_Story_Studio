import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

// Only module delivery is interrupted. All reads and saves reach the Rust
// service. No synthetic history replies or prepopulated revision identifiers.
await runStudio(async({page,open,commands})=>{
  const test=id=>page.getByTestId(id)
  const role=(role,name,where=page)=>where.getByRole(role,{name,exact:true})
  // Vite serves .tsx in development and hashed chunks in a packaged build.
  // Block only the script so a stylesheet failure cannot satisfy the test.
  const layout=/\/LayoutTemplateDialog(?:-[\w-]+\.js|\.tsx)(?:\?|$)/u
  const comparison=/\/FileCompareDialog(?:-[\w-]+\.js|\.tsx)(?:\?|$)/u
  const revisions=/\/HistoryCompare(?:-[\w-]+\.js|\.tsx)(?:\?|$)/u
  const lazy=url=>[layout,comparison,revisions].some(chunk=>chunk.test(url))
  const resources=()=>page.evaluate(()=>performance.getEntriesByType('resource').map(e=>e.name))
  const prose=page.locator('textarea.prose')
  const draft='港'.repeat(4095)+'🌌\n港口已封。'
  const later=draft+'\n钟楼里亮起了灯。'
  const save=async text=>{
    await prose.fill(text)
    await prose.press('Control+s')
    await page.getByText('已保存',{exact:true}).first().waitFor()
  }
  assert.deepEqual((await resources()).filter(lazy),[])
  await save(draft)
  // The distribution may preload a chunk before import() requests it again.
  // Keep the outage active through the first session and lift it on reload.
  const fail=route=>route.abort('failed')
  await page.route(layout,fail)
  await role('button','布局模板').first().click()
  const unavailable=role('dialog','工具未能打开')
  await unavailable.getByRole('alert').filter({hasText:'布局模板'}).waitFor()
  await role('button','返回写作区',unavailable).click()
  await unavailable.waitFor({state:'detached'})
  assert.equal(await prose.inputValue(),draft)
  const showComparison=async()=>{
    await role('button','文件').click()
    await role('menuitem','对照外部稿').click()
  }
  await page.route(comparison,fail)
  await showComparison()
  await unavailable.getByRole('alert').filter({hasText:'对照外部稿'}).waitFor()
  await role('button','返回写作区',unavailable).click()
  await unavailable.waitFor({state:'detached'})
  assert.equal(await prose.inputValue(),draft)
  assert.ok(await prose.isEditable())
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
  await page.route(revisions,fail)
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
  for(const chunk of [layout,comparison,revisions])await page.unroute(chunk,fail)
  await open()
  assert.equal(await prose.inputValue(),later)
  await showComparison()
  const external=role('dialog','对照外部稿')
  await role('button','选择对照稿',external).waitFor()
  await role('button','关闭',external).click()
  await external.waitFor({state:'detached'})
  assert.ok(!commands.includes('choose_manuscript_source'))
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
