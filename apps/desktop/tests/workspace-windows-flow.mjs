import assert from 'node:assert/strict'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'

// Run only through writing-smoke.mjs against an isolated Windows Development
// executable. All windows below are live WebView2 pages of that process.
export async function run(ctx) {
  const role=(page,type,name)=>page.getByRole(type,{name,exact:true})
  const button=(page,name)=>role(page,'button',name)
  const panel=()=>role(ctx.page,'dialog','辅助窗口')
  const library=()=>ctx.page.getByRole('button',{name:/^新建项目/}).first()
  async function settings() {
    const toolbar=ctx.button('辅助窗口')
    if (await toolbar.isVisible()) await toolbar.click()
    else {
      await ctx.button('视图').click()
      await role(ctx.page,'menuitem','辅助窗口').click()
    }
    await panel().waitFor()
    return panel()
  }
  const observed=new Set()
  async function child(title) {
    const browser=ctx.page.context().browser()
    assert.ok(browser)
    const end=Date.now()+30000
    do {
      for (const page of browser.contexts().flatMap(context=>context.pages())) {
        if (page===ctx.page || observed.has(page) || page.isClosed()) continue
        if (await role(page,'heading',title).isVisible().catch(()=>false)) {
          observed.add(page)
          page.setDefaultTimeout(35000)
          return page
        }
      }
      await delay(150)
    } while (Date.now()<end)
    throw new Error('Did not find separate native WebView for '+title)
  }
  function saved(page) {return role(page,'main','已保存正文').locator('article')}
  function closed(page) {return page.waitForEvent('close',{timeout:30000})}
  async function locate(page) {
    await button(page,'在主窗口定位').click()
    await page.getByText('主窗口已定位到该章节。',{exact:true}).waitFor()
  }
  async function verifyText(expected) {
    const rows=await ctx.inspectDatabase([
      'import json,pathlib,sqlite3,sys',
      "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True,timeout=5)",
      'assert db.execute("PRAGMA integrity_check").fetchone()==("ok",)',
      'assert not db.execute("PRAGMA foreign_key_check").fetchall()',
      'rows=db.execute("""SELECT s.title,b.content_json FROM document_sections s',
      '  JOIN document_items i ON i.section_id=s.id AND i.document_id=s.document_id',
      '  JOIN content_blocks b ON b.id=i.standalone_content_block_id AND b.owner_document_id=i.document_id',
      '  WHERE b.deleted_at IS NULL ORDER BY s.sort_order""")',
      'print(json.dumps([[title,json.loads(body)["text"]] for title,body in rows]))',
      'db.close()',
    ])
    assert.deepEqual(JSON.parse(rows),expected)
  }

  await ctx.launch()
  await ctx.createProject()
  await ctx.page.evaluate(()=>localStorage.setItem('vss.test.main-workspace-marker','studio'))
  const first='潮水尚未退去。'
  const changed='潮水尚未退去。\n窗外传来三声钟响。'
  const second='旧渡船回到码头。'
  await ctx.draft().fill(first)
  const opening=await settings()
  await opening.getByRole('button',{name:'独立对照',exact:true}).click()
  const reference=await child('独立对照')
  assert.equal(await saved(reference).textContent(),first)
  assert.notEqual(new URL(reference.url()).origin,new URL(ctx.page.url()).origin)
  assert.equal(await reference.evaluate(()=>localStorage.getItem('vss.test.main-workspace-marker')),null)
  assert.equal(await reference.evaluate(async()=>{
    try {await window.__TAURI_INTERNALS__.invoke('save_document',{});return 'ALLOWED'}
    catch (error) {return String(error)}
  }),'COMMAND_PERMISSION_DENIED')
  await verifyText([['第一章',first]])
  await ctx.pass('A separate native WebView receives saved text while IPC and browser storage isolate the editor')

  await locate(reference)
  await ctx.button('新建章节').click()
  await ctx.input('章节名称').fill('渡口')
  await ctx.button('创建章节').click()
  await ctx.chapter('渡口').and(ctx.page.locator('[aria-pressed=true]')).waitFor()
  await ctx.draft().fill(second)
  await (await settings()).getByRole('button',{name:'章节定位',exact:true}).click()
  const navigator=await child('章节定位')
  assert.equal(await saved(navigator).textContent(),second)
  assert.equal(await saved(reference).textContent(),first)
  await locate(navigator)
  const remember=await settings()
  await button(remember,'将窗口移回屏幕').click()
  await remember.getByText('辅助窗口已移回可见屏幕。',{exact:true}).waitFor()
  await button(remember,'记住当前布局').click()
  await remember.getByText('辅助窗口布局已保存。',{exact:true}).waitFor()
  await button(remember,'关闭').click()

  // Stay on the first chapter in the reference pane while the main window
  // changes it. The navigation request must persist the change before moving.
  await ctx.chapter('第一章').click()
  await ctx.draft().fill(changed)
  assert.equal(await saved(reference).textContent(),first)
  await locate(navigator)
  await ctx.chapter('渡口').and(ctx.page.locator('[aria-pressed=true]')).waitFor()
  assert.equal(await ctx.draft().inputValue(),second)
  await verifyText([['第一章',changed],['渡口',second]])
  await ctx.pass('Independent targets remain stable and cross-window navigation flushes pending text')

  const referenceClosed=closed(reference)
  const navigatorClosed=closed(navigator)
  await ctx.button('文件').click()
  await role(ctx.page,'menuitem','关闭项目').click()
  await Promise.all([referenceClosed,navigatorClosed,library().waitFor()])
  await ctx.closeWindow()

  await ctx.launch()
  await ctx.openProject()
  await button(await settings(),'恢复已记住的布局').click()
  const restoredReference=await child('独立对照')
  const restoredNavigator=await child('章节定位')
  assert.equal(await saved(restoredReference).textContent(),changed)
  assert.equal(await saved(restoredNavigator).textContent(),second)
  await restoredReference.screenshot({path:join(ctx.root,'workspace-reference.png')})
  await restoredNavigator.screenshot({path:join(ctx.root,'workspace-navigator.png')})
  await locate(restoredNavigator)
  const windowsClosed=Promise.all([closed(restoredReference),closed(restoredNavigator)])
  await ctx.button('文件').click()
  await role(ctx.page,'menuitem','退出 vss').click()
  await ctx.exited()
  await windowsClosed
  await verifyText([['第一章',changed],['渡口',second]])
  await ctx.pass('Closing and restarting restores each saved layout target and main exit closes all windows')
}
