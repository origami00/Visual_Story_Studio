// Verify hotkeys, non-destructive version management, visible layout changes
// and the exact read boundary with the previously delivered chapter program.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { readFile } from 'node:fs/promises'
import { readDisk } from './history-flow.mjs'

const hash = async name => createHash('sha256').update(await readFile(name)).digest('hex')

export async function run(ctx,chapterExe) {
  assert.equal(await hash(chapterExe),'a662e75f5b45d2169fad2d3eb99679f33f26574aaad88998f6d633589f3b7390')
  const test = id => ctx.page.getByTestId(id)
  const row = id => test('history-row').and(ctx.page.locator('[data-id="'+id+'"]'))
  const keys = shortcut => ctx.page.keyboard.press(shortcut)
  const open = async () => {
    if (!await test('history-pane').isVisible()) await keys('Control+h')
    await test('history-pane').waitFor()
  }
  const draft = [
    '　　开往白沙岛的末班船是晚上七点。六点五十，同一座灯塔在海面上亮了两次。',
    '',
    '　　阿澄把车票夹进书里。坐在她对面的老人伸手指了指窗外。',
    '　　“看见了吗？”',
    '　　“看见了。一座在港口，另一座在哪儿？”',
    '',
    '　　老人摇摇头，翻开一本已经泡皱的航海日志。扉页上写着她母亲的名字。',
    '　　“还记得她的笔迹吗？”',
    '',
    '　　她伸出手去。汽笛响了，老人却把书合上了。'
  ].join('\n')
  const changed = draft.replace('晚上七点','傍晚六点半').replace('六点五十','六点二十')
    .replace('把车票夹进书里','把半张船票折成一只纸船')
    .replace('　　“看见了吗？”\n','').replace('　　她伸出手去。','　　她认出了那两个写歪的字。\n　　她伸出手去。')
  const title = '灯塔亮了两次 · 初稿'
  const note = '保留末班船的时间，重写老人递出日志的动作。'
  await ctx.launch()
  await ctx.createProject()
  await ctx.draft().fill(draft)
  await keys('Control+Alt+s')
  const dialog=test('history-dialog')
  await dialog.waitFor()
  await test('name-input').fill(title)
  await test('note-input').fill(note)
  await ctx.page.evaluate(()=>{
    window.guardKeys=[]
    window.addEventListener('keydown',e=>{
      if(['F5','KeyR','KeyP','KeyW'].includes(e.code)) {
        // Retain the native event, then examine it after propagation. A
        // microtask in the capture listener can run before later listeners.
        window.guardKeys.push(e)
      }
    },true)
  })
  for(const shortcut of ['F5','Control+r','Control+p','Control+w']) await keys(shortcut)
  ctx.evidence.guardKeys=await ctx.page.evaluate(()=>window.guardKeys.map(e=>[e.code,e.defaultPrevented]))
  console.log('Protected keys after dispatch:',JSON.stringify(ctx.evidence.guardKeys))
  assert.deepEqual(ctx.evidence.guardKeys,[['F5',true],['KeyR',true],['KeyP',true],['KeyW',true]])
  await ctx.nativeControl('close').completed
  await ctx.page.getByText(/请先完成版本操作/).waitFor()
  assert.equal(await test('name-input').inputValue(),title)
  assert.equal(await test('note-input').inputValue(),note)
  assert.equal((await readDisk(ctx)).versions.filter(r=>r.summary.category==='manual').length,0)
  await ctx.snap('01-protected-version-form')
  await test('history-confirm').click()
  await dialog.waitFor({state:'hidden'})
  const before=await readDisk(ctx)
  const named=before.versions.find(r=>r.summary.name===title)
  assert.ok(named)
  assert.equal(named.snapshot.targetBody.text,draft)
  assert.equal(named.summary.note,note)
  await ctx.pass('Keyboard and native WM_CLOSE leave pending version metadata in place. Only the subsequent confirmation creates the snapshot')

  await row(named.id).click()
  await test('history-star').click()
  await test('history-star').and(ctx.page.locator('[aria-pressed=true]')).waitFor()
  const starred=await readDisk(ctx)
  assert.deepEqual(starred.versions,before.versions)
  assert.deepEqual(starred.chapters,before.chapters)
  assert.deepEqual(starred.documents,before.documents)
  assert.equal(starred.receipts.filter(r=>r.kind==='history.star').length,1)
  await test('history-filter').selectOption('starred')
  await row(named.id).waitFor()
  assert.equal(await test('history-row').count(),1)
  await ctx.button('总览').click()
  await test('open-history').click()
  await test('history-pane').waitFor()
  await keys('Alt+Shift+f')
  await test('history-pane').waitFor({state:'hidden'})
  await keys('Control+h')
  await test('history-pane').waitFor()
  await row(named.id).click()
  await ctx.button('版本历史区域操作').click()
  await ctx.page.getByRole('menuitem',{name:'最大化区域',exact:true}).click()
  await ctx.draft().waitFor({state:'hidden'})
  await test('history-preview').waitFor()
  await ctx.snap('02-independent-history')
  await ctx.button('还原区域').click()
  await ctx.draft().waitFor()
  await ctx.pass('Starred immutable version survives overview, focus mode and the independent maximized history editor')

  await ctx.draft().fill(changed)
  await ctx.page.locator('.save-state.clean').waitFor()
  await row(named.id).click()
  await ctx.page.waitForFunction(text=>document.querySelector('[data-testid=history-preview]')?.textContent===text,draft)
  await ctx.draft().focus()
  await keys('Control+Home')
  await ctx.snap('03-writing-with-history')
  await test('history-compare-open').click()
  const compare=test('history-compare')
  await compare.and(ctx.page.locator('[aria-busy=false]')).waitFor()
  await compare.getByTestId('history-compare-left').waitFor()
  for(const kind of ['change','insert','delete']) {
    assert.ok(await compare.locator('[data-diff-kind='+kind+'] .hc-kind').first().innerText(),kind+' has a non-color indicator')
  }
  await ctx.snap('04-version-changes')
  await test('history-cancel').click()
  await keys('Control+h')
  await test('history-pane').waitFor({state:'hidden'})
  const baseline=await readDisk(ctx)
  await ctx.closeWindow()
  const firstHash=await hash(ctx.database)

  await ctx.launch(chapterExe)
  await ctx.folderDialog(ctx.page.getByRole('button',{name:/^打开项目/}),'打开 vss 项目文件夹',ctx.location)
  await ctx.page.getByRole('alert').filter({hasText:'DATABASE_SCHEMA_NEWER_THAN_APP'}).waitFor()
  assert.equal(await ctx.draft().count(),0)
  assert.equal(await hash(ctx.database),firstHash)
  await ctx.snap('05-chapter-build-read-boundary')
  await ctx.closeWindow()
  assert.equal(await hash(ctx.database),firstHash)
  assert.deepEqual(await readDisk(ctx),baseline)
  await ctx.pass('The verified chapter executable rejects the newer schema and preserves SQLite bytes')

  await ctx.launch()
  await ctx.openProject()
  await open()
  await test('history-filter').selectOption('starred')
  await row(named.id).click()
  await test('history-star').and(ctx.page.locator('[aria-pressed=true]')).waitFor()
  assert.equal(await test('history-preview').textContent(),draft)
  await test('history-star').click()
  await test('history-row').waitFor({state:'hidden'})
  await test('history-filter').selectOption('manual')
  await row(named.id).click()
  await test('history-star').and(ctx.page.locator('[aria-pressed=false]')).waitFor()
  assert.equal(await ctx.draft().inputValue(),changed)
  const after=await readDisk(ctx)
  assert.deepEqual(after.versions,baseline.versions)
  assert.equal(after.receipts.filter(r=>r.kind==='history.star').length,2)
  await ctx.closeWindow()
  await ctx.pass('Stars survive a process restart and can be cleared without mutating versions or text')
}
