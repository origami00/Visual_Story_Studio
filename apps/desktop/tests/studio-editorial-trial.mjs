// One manuscript, two author-requested closes, real SQLite reopens and
// read-only delivery review. No production project or output token is used.
import {runStudio} from './studio-native.mjs'
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { mkdir, writeFile } from 'node:fs/promises'
import { join } from 'node:path'

const out = process.env.VSS_EDITORIAL_EVIDENCE_DIR
if (out) await mkdir(out)

const chapters = [
  ['封港前','凌晨五点，许澄站在检票口，手心里捏着一把生锈的钥匙。\n\n海雾漫过堤岸，值班室的收音机里传来封港的消息。\n\n最后一盏雾灯也熄灭了。'],
  ['回航','最后一盏雾灯也熄灭了。\n\n船舱里，许澄翻出那张旧船票。背面写着一行小字，。\n\n“要是起雾，就去北岸等我。”'],
  ['回航','雾散时，北岸的钟响了三下。\n\n许澄推开值班室的门。窗台上有一只信封，封口压着另一把钥匙。\n\n【待补】']
]
const repeat = '最后一盏雾灯也熄灭了。'
const note = '两章从不同位置看同一盏灯。保留这句，作为转场。'
const closing = '她把两把钥匙并在一起，齿痕严丝合缝。'
await runStudio(async ({ page, request, open, commands, schema }) => {
  const [{id:projectId}] = (await request('list_projects',{})).value
  const call = async (cmd,args={}) => {
    const res = await request(cmd,{projectId,...args})
    assert.equal(res.error,undefined,cmd+' '+res.error)
    return res.value
  }
  let work=(await call('refresh_project')).works[0]
  assert.equal(work.title,'远山')
  const {documentId}=work
  let current=work.chapters[0].id
  for(const [i,[title,text]] of chapters.entries()){
    const result=await call('edit_chapters',{documentId,chapterId:current,expectedRevision:work.revision,action:{kind:i?'create':'rename',title},commandId:randomUUID()})
    work=result.work
    current=result.selectedId
    assert.equal(work.chapters[i].id,current)
    work.revision=await call('save_document',{request:{projectId,documentId,chapterId:current,expectedRevision:work.revision,commandId:randomUUID(),text}})
  }
  const field=page.getByRole('textbox',{name:'正文',exact:true})
  const btn=name=>page.getByRole('button',{name,exact:true})
  const dlg=name=>page.getByRole('dialog',{name,exact:true})
  const proof=dlg('文稿校对'),marks=dlg('书签与批注'),send=dlg('导出作品')
  const [first,second,third]=work.chapters.map(c=>c.id)
  const stable=()=>page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done))))
  const snap=async name=>{
    if (!out) return
    await page.mouse.move(4,4)
    await page.evaluate(()=>document.fonts.ready)
    await stable()
    await page.screenshot({path:join(out,name+'.png'),animations:'disabled'})
    console.log('Captured',name)
  }
  const focus=async()=>page.waitForFunction(()=>document.querySelector('textarea.prose')===document.activeElement && !document.activeElement.readOnly)
  const selection=async(id,quote)=>{
    await focus()
    await page.waitForFunction(([id,quote])=>{
      const a=document.activeElement
      return a?.dataset.document===id&&a.value.slice(a.selectionStart,a.selectionEnd)===quote
    },[id,quote])
    assert.equal(await field.evaluate(a=>a.value.slice(a.selectionStart,a.selectionEnd)),quote)
  }
  const end=async()=>{await page.evaluate(()=>window.synthetic.close());await page.waitForFunction(()=>window.synthetic.closed)}
  const read=async()=>{const stored=await call('refresh_project');assert.deepEqual(stored.drafts,[]);return stored.works.find(w=>w.documentId===documentId)}
  const entries=async()=>call('list_annotations',{workId:work.id,documentId,expectedRevision:(await read()).revision})
  await page.setViewportSize({width:1280,height:800})
  await open()
  await focus()
  assert.equal(await field.getAttribute('data-document'),first)
  assert.deepEqual((await read()).chapters.map(ch=>[ch.title,ch.text]),chapters)
  await snap('00-open')
  const marker=commands.length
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
  await page.keyboard.insertText('返程票')
  await end()
  await open()
  await focus()
  const expected=chapters.map(([,text])=>text)
  expected[1]=expected[1].replace('旧船票','返程票')
  assert.equal(await field.getAttribute('data-document'),second)
  assert.equal(await field.inputValue(),expected[1])
  assert.deepEqual((await read()).chapters.map(c=>c.text),expected)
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
  assert.deepEqual(await entries(),[])
  await snap('04-draft')
  await btn('保存批注').click()
  await marks.getByText('已添加批注',{exact:true}).waitFor()
  await btn('未处理 1').click()
  const [original]=await entries()
  assert.equal(original.version,1)
  assert.equal(original.status,'open')
  await snap('05-notes')
  await btn('标为解决').click()
  await marks.getByText('当前筛选下的批注已全部解决').waitFor()
  await btn('查看已解决批注').click()
  const [resolved]=await entries()
  assert.deepEqual([resolved.id,resolved.status,resolved.version],[original.id,'resolved',2])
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
  expected[1]=expected[1].replace('，。','。')
  await btn('继续校对').click()
  await proof.getByText('2 处待核对',{exact:true}).waitFor()
  await proof.getByLabel('校对类别').selectOption('placeholder')
  await proof.getByText('1 处待核对').waitFor()
  assert.equal(await proof.locator('mark').textContent(),'【待补】')
  const [updated]=await entries()
  assert.deepEqual([updated.id,updated.status,updated.version],[original.id,'resolved',3])
  await snap('08-marker')
  await btn('定位到正文').click()
  await selection(third,'【待补】')
  await page.keyboard.insertText(closing)
  expected[2]=expected[2].replace('【待补】',closing)
  await end()
  await open()
  await focus()
  const latest=await read()
  assert.deepEqual(latest.chapters.map(c=>c.text),expected)
  assert.deepEqual(latest.chapters.map(c=>c.id),[first,second,third])
  assert.equal(await field.getAttribute('data-document'),third)
  assert.equal(await field.inputValue(),expected[2])
  assert.equal(await btn('继续校对').count(),0)
  const notes=await entries()
  assert.equal(notes.length,1)
  assert.deepEqual([notes[0].chapterId,notes[0].quote,notes[0].start,notes[0].body,notes[0].status,notes[0].version],[second, repeat,0,note,'resolved',updated.version])
  assert.deepEqual(notes[0],updated)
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
  await send.getByRole('button',{name:'关闭',exact:true}).click()
  assert.deepEqual(await read(),latest)
  const active=commands.slice(marker)
  const counts=Object.fromEntries([...new Set(active)].map(cmd=>[cmd,active.filter(c=>c===cmd).length]))
  assert.equal(counts.change_annotation,2)
  assert.equal(counts.save_document,3)
  assert.ok(!counts.write_export&&!counts.choose_export_directory)
  assert.equal(await page.evaluate(note=>JSON.stringify(localStorage).includes(note),note),false)
  const evidence={schema,client:process.env.VSS_STUDIO_DIST==='1'?'dist':'source',reopens:2,changes:3,annotations:notes.length,status:notes[0].status,
    counts,chapters,expected,note,closing,repeat,versions:[original.version,resolved.version,updated.version],reviewOrder:[1,3,2],sourceUnchangedAfterPreview:true}
  if (out) await writeFile(join(out,'trial.json'), JSON.stringify(evidence,null,2)+'\n',{flag:'wx'})
  console.log('PASS three saved changes, one resolved mark, two reopens, ordered 1/3/2 review without publication')
},{timeoutMs:26000})
