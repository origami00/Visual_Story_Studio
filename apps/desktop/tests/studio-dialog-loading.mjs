// Cancellation and load failure from the real application entry. This fixture
// only modifies network delivery of local Vite modules, never business replies.
import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

await runStudio(async({page,open,commands})=>{
  const role=(role,name,where=page)=>where.getByRole(role,{name,exact:true})
  const tool=async name=>{
    await role('button','视图').click()
    await role('menuitem',name).click()
  }
  const prose=page.locator('textarea.prose')
  const sample='雾散了，旧渡口还在。'
  const stats='写作统计'
  const notes='书签与批注'
  const selection=()=>prose.evaluate(el=>[el.selectionStart,el.selectionEnd])
  // Match the actual source and built entry names, never their CSS files.
  const lazy=/\/(WritingStatsDialog|AnnotationPanel|PromptTasksDialog|WorkspacePanel|[Pp]rojectCenter)(?:-[\w-]+\.js|\.tsx)(?:\?|$)/u
  const resources=await page.evaluate(()=>performance.getEntriesByType('resource').map(e=>e.name))
  assert.deepEqual(resources.filter(url=>lazy.test(url)),[])
  await prose.fill(sample)
  await prose.press('Control+s')
  await page.getByText('已保存',{exact:true}).first().waitFor()
  await prose.evaluate(el=>el.setSelectionRange(4,7))
  const statsUrl=/\/WritingStatsDialog(?:-[\w-]+\.js|\.tsx)(?:\?|$)/u
  let unblock
  const paused=new Promise(resolve=>{unblock=resolve})
  // A built application can preload and import the same module.
  const delayStats=async route=>{await paused;await route.continue()}
  await page.route(statsUrl,delayStats)
  const finished=page.waitForEvent('requestfinished',{predicate:req=>statsUrl.test(req.url())})
  try{
    await tool(stats)
    const pending=role('dialog','正在打开工具')
    await role('button','取消',pending).click()
    await pending.waitFor({state:'detached'})
  }finally{
    unblock()
  }
  await finished
  await page.unroute(statsUrl,delayStats)
  // Wait for evaluation as well as delivery, so a late completion is observable.
  await page.evaluate(async url=>{await import(url)},(await finished).url())
  assert.equal(await page.locator('dialog[open]').count(),0)
  assert.equal(commands.includes('writing_activity'),false)
  assert.deepEqual(await selection(),[4,7])
  await tool(stats)
  const dialog=role('dialog',stats)
  await dialog.getByTestId('stats-chapter-count').filter({hasText:String([...sample].length)}).waitFor()
  await dialog.getByTestId('stats-day-added').filter({hasText:/\d/}).waitFor()
  assert.ok(commands.includes('writing_activity'))
  await role('button','关闭写作统计',dialog).click()
  await dialog.waitFor({state:'detached'})
  const notesUrl=/\/AnnotationPanel(?:-[\w-]+\.js|\.tsx)(?:\?|$)/u
  const blockNotes=route=>route.abort('failed')
  await page.route(notesUrl,blockNotes)
  await tool(notes)
  const failed=role('dialog','工具未能打开')
  await failed.getByRole('alert').filter({hasText:notes}).waitFor()
  await role('button','返回写作区',failed).click()
  await failed.waitFor({state:'detached'})
  await page.unroute(notesUrl,blockNotes)
  assert.equal(await prose.inputValue(),sample)
  assert.deepEqual(await selection(),[4,7])
  assert.equal(commands.includes('list_annotations'),false)
  await prose.press('End')
  await page.keyboard.insertText('新船抵岸。')
  await prose.press('Control+s')
  await page.getByText('已保存',{exact:true}).first().waitFor()
  await open()
  assert.equal(await prose.inputValue(),sample+'新船抵岸。')
  await tool(notes)
  const annotations=role('dialog',notes)
  await role('button','添加批注',annotations).waitFor()
  assert.ok(commands.includes('list_annotations'))
  await role('button','关闭书签与批注',annotations).click()
  await annotations.waitFor({state:'detached'})
  assert.equal(commands.filter(c=>c==='save_document').length,2)
},{timeoutMs:20000,startupTimeoutMs:900000})
