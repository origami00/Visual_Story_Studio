// One shared author journey. The host controls how to close and relaunch,
// and how to inspect the disposable project independently of the UI.
import assert from 'node:assert/strict'
import { chapters, repeat, note, closing } from './editorial-sample.mjs'
import { prepareEditorialManuscript } from './editorial-setup.mjs'
import { verifyEditorialDisk } from './editorial-disk.mjs'

// Recreate every locator after a native process exit.
function controls(page) {
  const field=page.getByRole('textbox',{name:'正文',exact:true})
  const btn=name=>page.getByRole('button',{name,exact:true})
  const dlg=name=>page.getByRole('dialog',{name,exact:true})
  const proof=dlg('文稿校对'),marks=dlg('书签与批注'),send=dlg('导出作品')
  const stable=()=>page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done))))
  const focus=async()=>page.waitForFunction(()=>document.querySelector('textarea.prose')===document.activeElement && !document.activeElement.readOnly)
  const selection=async(id,quote)=>{
    await focus()
    await page.waitForFunction(([id,quote])=>{
      const a=document.activeElement
      return a?.dataset.document===id&&a.value.slice(a.selectionStart,a.selectionEnd)===quote
    },[id,quote])
    assert.equal(await field.evaluate(a=>a.value.slice(a.selectionStart,a.selectionEnd)),quote)
  }
  return {field,btn,proof,marks,send,stable,focus,selection}
}

async function readAndEdit({page,snap,editAndClose}, [first,second]) {
  const {field,btn,stable,focus,selection}=controls(page)
  await focus()
  assert.equal(await field.getAttribute('data-document'),first)
  await snap('00-open')
  await btn('阅读作品').click()
  const pane=page.getByRole('region',{name:'主阅读区',exact:true})
  await pane.getByLabel('主阅读区模式').selectOption('continuous')
  await pane.getByLabel('主阅读区跳转章节').selectOption(second)
  await stable()
  await pane.locator('.reader-scroll').evaluate((view,id)=>{
    const p=view.querySelector('[data-reader-id="'+id+'"]').querySelectorAll('p')[2]
    const from=p.textContent.indexOf('旧船票')
    if (from<0) throw Error('missing text')
    view.focus({preventScroll:true})
    p.scrollIntoView({block:'center'})
    window.getSelection().setBaseAndExtent(p.firstChild,from,p.firstChild,from+3)
  },second)
  assert.equal(await page.evaluate(()=>getSelection().toString()),'旧船票')
  await snap('01-read')
  await btn('主阅读区回正文修改').click()
  await selection(second,'旧船票')
  await snap('02-edit')
  await editAndClose('返程票')
}

async function reviewAndRevise({page,snap,editAndClose}, expected, check) {
  const {field,btn,proof,marks,focus,selection}=controls(page)
  const [first,second,third]=expected.map(c=>c.id)
  await focus()
  assert.equal(await field.getAttribute('data-document'),second)
  assert.equal(await field.inputValue(),expected[1].text)
  await btn('文稿').click()
  await page.getByRole('menuitem',{name:'文稿校对',exact:true}).click()
  await proof.getByText('3 处待核对').waitFor()
  assert.equal(await proof.locator('mark').textContent(),repeat)
  await snap('03-proof')
  await btn('查看前一处 · 第 1 章 · 第 5 行 · 第 1 列').click()
  await selection(first,repeat)
  await btn('继续校对').click()
  await proof.getByText('3 处待核对').waitFor()
  await btn('写修改建议').click()
  const box=marks.getByRole('textbox',{name:'批注内容',exact:true})
  await box.fill(note)
  assert.equal(await marks.locator('blockquote').textContent(),repeat)
  await check('draft')
  await snap('04-draft')
  await btn('保存批注').click()
  await marks.getByText('已添加批注',{exact:true}).waitFor()
  await btn('未处理 1').click()
  const annotation={chapterId:second,quote:repeat,body:note,start:0,status:'open',version:1}
  await check('open',annotation)
  await snap('05-notes')
  await btn('标为解决').click()
  await marks.getByText('当前筛选下的批注已全部解决').waitFor()
  await btn('查看已解决批注').click()
  annotation.status='resolved'
  annotation.version=2
  await check('resolved',annotation)
  await snap('06-resolved')
  await btn('定位原文').click()
  await selection(second,repeat)
  await btn('继续校对').click()
  await proof.getByText('3 处待核对').waitFor()
  await btn('略过此处').click()
  await proof.getByText('2 处待核对',{exact:false}).waitFor()
  assert.equal(await proof.locator('mark').textContent(),'，。')
  await snap('07-punct')
  await btn('定位到正文').click()
  await selection(second,'，。')
  await page.keyboard.insertText('。')
  expected[1].text=expected[1].text.replace('，。','。')
  await btn('继续校对').click()
  await proof.getByText('2 处待核对',{exact:true}).waitFor()
  await proof.getByLabel('校对类别').selectOption('placeholder')
  await proof.getByText('1 处待核对').waitFor()
  assert.equal(await proof.locator('mark').textContent(),'【待补】')
  annotation.version=3
  await check('reanchored',annotation)
  await snap('08-marker')
  await btn('定位到正文').click()
  await selection(third,'【待补】')
  await editAndClose(closing)
  expected[2].text=expected[2].text.replace('【待补】',closing)
  return annotation
}

async function reviewDelivery({page,snap}, expected, noteId) {
  const {field,btn,marks,send,focus}=controls(page)
  await focus()
  assert.equal(await field.getAttribute('data-document'),expected[2].id)
  assert.equal(await field.inputValue(),expected[2].text)
  assert.equal(await btn('继续校对').count(),0)
  await btn('书签与批注').click()
  await btn('已解决 1').click()
  const detail=marks.locator('.an-detail')
  await detail.getByRole('button',{name:'重新打开',exact:true}).waitFor()
  assert.equal(await detail.getAttribute('data-entity-id'),noteId)
  assert.equal(await detail.locator('blockquote').textContent(),repeat)
  assert.equal(await detail.locator('.an-body').textContent(),note)
  await btn('关闭书签与批注').click()
  await marks.waitFor({state:'hidden'})
  // Dismissing this dialog can return focus to its toolbar trigger.
  await field.focus()
  await focus()
  await snap('09-reopen')
  await field.press('Control+Shift+e')
  const summary=send.locator('[data-testid=export-summary][data-source-hash]')
  await summary.waitFor()
  await btn('自选章节').click()
  await send.locator('[data-move=up]').nth(2).click()
  await send.getByRole('checkbox',{name:'每章单独成文件'}).check()
  await summary.waitFor()
  const list=send.getByTestId('export-files')
  await list.locator('summary').click()
  assert.deepEqual(await list.locator('li').allTextContents(),['001-封港前.txt','002-回航.txt','003-回航.txt'])
  await snap('10-order')
  await btn('核对文件 002-回航.txt').click()
  const text=send.getByTestId('export-review-text')
  const file=send.getByTestId('export-review-file')
  assert.ok((await text.textContent()).endsWith(closing))
  assert.match(await file.textContent(),/002-回航\.txt$/)
  await snap('11-catalog')
  await btn('下一同名章 · 2').click()
  assert.match(await file.textContent(),/003-回航\.txt$/)
  assert.ok((await text.textContent()).includes('返程票'))
  assert.ok(!(await text.textContent()).includes('，。'))
  await snap('12-namesake')
}

// Stop at the second namesake so the portable test can prove that the
// preview is read-only and Windows can continue through the folder picker.
export async function runEditorialJourney(ctx) {
  const expected=await prepareEditorialManuscript(ctx.page,chapters)
  const disk={}
  async function check(stage,annotation=null) {
    const state=await verifyEditorialDisk(ctx.inspectDatabase,expected,annotation)
    if (annotation && disk.open) {
      assert.equal(state.noteId,disk.open.noteId)
      assert.equal(state.anchorId,disk.open.anchorId)
    }
    disk[stage]=state
    await ctx.onCheck?.(stage,state,expected,annotation)
  }

  await check('setup')
  await readAndEdit(ctx,expected.map(c=>c.id))
  expected[1].text=expected[1].text.replace('旧船票','返程票')
  await check('firstClose')
  await ctx.reopen()
  const annotation=await reviewAndRevise(ctx,expected,check)
  await check('secondClose',annotation)
  await ctx.reopen()
  await check('reopened',annotation)
  assert.deepEqual(disk.draft,disk.firstClose)
  assert.deepEqual(disk.reopened,disk.secondClose)
  for (const [stage,edits] of Object.entries({firstClose:1,open:1,resolved:1,reanchored:2,secondClose:3})) {
    assert.equal(disk[stage].documentRevision,disk.setup.documentRevision+edits,stage)
  }
  await reviewDelivery(ctx,expected,disk.open.noteId)
  await check('preview',annotation)
  assert.deepEqual(disk.preview,disk.reopened)
  return {expected,annotation,disk}
}

export async function run(ctx) {
  const { verifyEditorialOutput }=await import('./editorial-output.mjs')
  await ctx.launch()
  await ctx.createProject()
  const evidence=ctx.evidence.editorial={disk:{},beforeClose:[]}
  const result=await runEditorialJourney({
    get page(){return ctx.page},
    snap:ctx.snap,
    inspectDatabase:ctx.inspectDatabase,
    async onCheck(stage,state) {
      evidence.disk[stage]=state
      if (stage==='firstClose') await ctx.pass('Read, edit and close immediately. The second chapter survived exit.')
      if (stage==='secondClose') await ctx.pass('Proof, resolve and revise. All text and the same resolved annotation survived exit.')
    },
    async editAndClose(text) {
      // Arm before typing. Starting PowerShell afterwards could allow the
      // idle save timer to finish and hide a missing close-time save.
      const signal=await ctx.nativeControl('close',undefined,undefined,true).arm()
      let state
      try {
        await ctx.page.keyboard.insertText(text)
        state=await ctx.page.locator('.save-state').getAttribute('class')
      } finally {
        await signal()
        await ctx.exited()
      }
      evidence.beforeClose.push(state)
      assert.match(state,/\b(dirty|saving)\b/)
    },
    async reopen() {
      await ctx.launch()
      await ctx.openProject()
      await ctx.verifyFixture()
    },
  })
  await ctx.verifyFixture()
  evidence.delivery=await verifyEditorialOutput(ctx,result.expected)
  await ctx.closeWindow()
  evidence.disk.afterExport=await verifyEditorialDisk(ctx.inspectDatabase,result.expected,result.annotation)
  assert.deepEqual(evidence.disk.afterExport,result.disk.preview)
  await ctx.pass('Verified the three TXT files in 1/3/2 order and the unchanged manuscript after the final exit.')
}
