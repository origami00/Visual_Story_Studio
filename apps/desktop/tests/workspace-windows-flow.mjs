import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'

// Run only through writing-smoke.mjs against an isolated Windows Development
// executable. All windows below are live WebView2 pages of that process.
export async function run(ctx) {
  const role=(page,type,name)=>page.getByRole(type,{name,exact:true})
  const button=(page,name)=>role(page,'button',name)
  const panel=()=>role(ctx.page,'dialog','辅助窗口')
  const library=()=>ctx.page.getByRole('button',{name:/^新建项目/}).first()
  const namedTask='资料核对'
  const emptyTask='只用主窗口'
  async function templates() {
    const launch=ctx.button('布局模板')
    if (await launch.isVisible()) await launch.click()
    else {
      await ctx.button('正文区域操作').click()
      await role(ctx.page,'menuitem','布局模板').click()
    }
    const dialog=role(ctx.page,'dialog','布局模板')
    await dialog.waitFor()
    return dialog
  }
  async function saveTask(name) {
    const dialog=await templates()
    await dialog.getByLabel('模板名称',{exact:true}).fill(name)
    await dialog.getByLabel('连同本项目辅助窗口',{exact:true}).check()
    await dialog.getByRole('button',{name:'保存当前布局',exact:true}).click()
    await dialog.getByRole('button',{name,exact:true}).waitFor()
    await dialog.getByRole('button',{name:'关闭布局模板',exact:true}).click()
  }
  async function applyTask(name) {
    const dialog=await templates()
    await dialog.getByRole('button',{name,exact:true}).click()
    await dialog.getByRole('button',{name:'应用布局',exact:true}).click()
    await dialog.getByRole('button',{name:'确认切换',exact:true}).click()
    await dialog.waitFor({state:'hidden'})
  }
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
  async function mainText(value) {
    await ctx.page.waitForFunction(text=>document.querySelector('textarea.prose')?.value===text,value)
    assert.equal(await ctx.draft().inputValue(),value)
  }
  async function verifyText(expected) {
    const rows=await ctx.inspectDatabase([
      'import json,pathlib,sqlite3,sys',
      "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True,timeout=5)",
      'assert db.execute("PRAGMA integrity_check").fetchone()==("ok",)',
      'assert not db.execute("PRAGMA foreign_key_check").fetchall()',
      'rows=db.execute("""SELECT d.title,coalesce(s.title,\'第一章\'),b.content_json FROM documents d',
      '  JOIN document_items i ON i.document_id=d.id LEFT JOIN document_sections s ON s.id=i.section_id AND s.document_id=i.document_id',
      '  JOIN content_blocks b ON b.id=i.standalone_content_block_id AND b.owner_document_id=i.document_id',
      '  WHERE b.deleted_at IS NULL ORDER BY CASE WHEN d.title=\'正文\' THEN 0 ELSE 1 END, coalesce(s.sort_order,0)""")',
      'print(json.dumps([[doc,title,json.loads(body)["text"]] for doc,title,body in rows]))',
      'db.close()',
    ])
    assert.deepEqual(JSON.parse(rows),expected)
  }

  await ctx.launch()
  await ctx.createProject()
  await ctx.closeWindow()
  assert.equal(ctx.evidence.mode,'workspace-windows')
  assert.equal(ctx.evidence.exits.length,1)
  const sibling='乙稿第一章保持自己的字节。'
  const ids=[randomUUID(),randomUUID(),randomUUID()]
  // This one-time fixture setup runs after the isolated exercise process has
  // exited. The editor has no operation that creates a sibling novel draft.
  await ctx.inspectDatabase([
    'import json,pathlib,sqlite3,sys',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=rw',uri=True,timeout=5)",
    'db.execute("PRAGMA foreign_keys=ON")',
    'db.execute("PRAGMA recursive_triggers=ON")',
    'db.execute("BEGIN IMMEDIATE")',
    'only=db.execute("SELECT work_id,title FROM documents").fetchall()',
    'assert len(only)==1 and only[0][1]=="正文"',
    `doc,item,block=json.loads(${JSON.stringify(JSON.stringify(ids))})`,
    'db.execute("INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?,?,\'对照文稿\',1,1)",(doc,only[0][0]))',
    `body=json.dumps(dict(text=${JSON.stringify(sibling)}),ensure_ascii=False)`,
    'db.execute("INSERT INTO content_blocks(id,origin_document_id,owner_document_id,block_type,content_json,created_at,updated_at) VALUES(?,?,?,\'vss.plain_text.v1\',?,1,1)",(block,doc,doc,body))',
    'db.execute("INSERT INTO document_items(id,document_id,item_type,standalone_content_block_id,created_at,updated_at) VALUES(?,?,\'standalone_content\',?,1,1)",(item,doc,block))',
    'assert not db.execute("PRAGMA foreign_key_check").fetchall()',
    'db.commit()',
    'db.close()',
  ])
  await ctx.launch()
  await ctx.openProject()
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
  assert.equal(await reference.evaluate(async()=>{
    try {await window.__TAURI_INTERNALS__.invoke('workspace_open_slots',{request:{specs:[],replace:true}});return 'ALLOWED'}
    catch (error) {return String(error)}
  }),'COMMAND_PERMISSION_DENIED')
  await verifyText([['正文','第一章',first],['对照文稿','第一章',sibling]])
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
  await reference.getByLabel('文稿',{exact:true}).selectOption({label:'潮声 · 对照文稿'})
  await saved(reference).filter({hasText:sibling}).waitFor()
  await locate(reference)
  await mainText(sibling)
  assert.ok(await ctx.chapter('第一章').and(ctx.page.locator('[aria-pressed=true]')).isVisible())
  await locate(navigator)
  await mainText(second)
  const remember=await settings()
  await button(remember,'将窗口移回屏幕').click()
  await remember.getByText('辅助窗口已移回可见屏幕。',{exact:true}).waitFor()
  await button(remember,'记住当前布局').click()
  await remember.getByText('辅助窗口布局已保存。',{exact:true}).waitFor()
  await button(remember,'关闭').click()
  await saveTask(namedTask)

  // Stay on the first chapter in the reference pane while the main window
  // changes it. The navigation request must persist the change before moving.
  await ctx.chapter('第一章').click()
  await ctx.draft().fill(changed)
  assert.equal(await saved(reference).textContent(),sibling)
  await locate(navigator)
  await ctx.chapter('渡口').and(ctx.page.locator('[aria-pressed=true]')).waitFor()
  assert.equal(await ctx.draft().inputValue(),second)
  await verifyText([['正文','第一章',changed],['正文','渡口',second],['对照文稿','第一章',sibling]])
  await ctx.pass('Independent targets remain stable and cross-window navigation flushes pending text')

  const referenceClosed=closed(reference)
  const navigatorClosed=closed(navigator)
  await ctx.button('文件').click()
  await role(ctx.page,'menuitem','关闭项目').click()
  await Promise.all([referenceClosed,navigatorClosed,library().waitFor()])
  await ctx.closeWindow()

  await ctx.launch()
  await ctx.openProject()
  await saveTask(emptyTask)
  await button(await settings(),'恢复已记住的布局').click()
  const restoredReference=await child('独立对照')
  const restoredNavigator=await child('章节定位')
  assert.equal(await saved(restoredReference).textContent(),sibling)
  assert.equal(await saved(restoredNavigator).textContent(),second)
  const rememberedClosed=Promise.all([closed(restoredReference),closed(restoredNavigator)])
  await applyTask(emptyTask)
  await rememberedClosed
  await applyTask(namedTask)
  const taskReference=await child('独立对照')
  const taskNavigator=await child('章节定位')
  assert.equal(await saved(taskReference).textContent(),sibling)
  assert.equal(await saved(taskNavigator).textContent(),second)
  const scopes=await ctx.page.evaluate(()=>{
    const {layouts}=JSON.parse(localStorage.getItem('vss.writer.areas.v2'))
    return layouts.templates.filter(template=>template.task).map(template=>template.task.slots)
  })
  assert.deepEqual(scopes.map(slots=>slots.length),[2,0])
  assert.ok(scopes[0].some(slot=>slot.target.documentId===ids[0]))
  assert.ok(!JSON.stringify(scopes).includes(sibling))
  await taskReference.screenshot({path:join(ctx.root,'workspace-reference.png')})
  await taskNavigator.screenshot({path:join(ctx.root,'workspace-navigator.png')})
  await locate(taskNavigator)

  // Open a third WebView from a reference panel, not from the current
  // manuscript. The chosen sibling has the same Work but another Document.
  await ctx.button('正文区域操作').click()
  await role(ctx.page,'menuitem','上下拆分').click()
  const preview=ctx.page.locator('[data-kind=preview]')
  await preview.getByLabel('对照作品',{exact:true}).selectOption(ids[0])
  await preview.getByText(sibling,{exact:true}).waitFor()
  const editor=await ctx.draft().elementHandle()
  await button(preview,'移到独立窗口').click()
  const moved=await child('独立对照')
  await preview.waitFor({state:'detached'})
  assert.equal(await saved(moved).textContent(),sibling)
  assert.equal(await moved.getByLabel('文稿',{exact:true}).inputValue(),ids[0])
  assert.equal(await ctx.draft().evaluate((el,old)=>el===old,editor),true)
  await mainText(second)
  assert.equal(await saved(taskNavigator).textContent(),second)
  const movedClosed=closed(moved)
  await button(moved,'关闭辅助窗口').click()
  await movedClosed
  await ctx.pass('Moving a distinct saved reference opens the third native slot and keeps the main editor and sibling views')
  const windowsClosed=Promise.all([closed(taskReference),closed(taskNavigator)])
  await ctx.button('文件').click()
  await role(ctx.page,'menuitem','退出 vss').click()
  await ctx.exited()
  await windowsClosed
  await verifyText([['正文','第一章',changed],['正文','渡口',second],['对照文稿','第一章',sibling]])
  await ctx.pass('Restart restores remembered and named task layouts, an empty task closes their exact window set, and main exit closes all windows')
}
