// P0-06-MANUSCRIPT-PICKER. writing-smoke owns both Windows processes.
// Only fixed synthetic basenames reach the picker helper. The application
// receives a selection through its own modal dialog, never a scripted path.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { lstat, mkdir, readFile, readdir, realpath, writeFile } from 'node:fs/promises'
import { basename, extname, join } from 'node:path'
import { readDisk } from './history-flow.mjs'

const title = '选择 TXT 或 Markdown 稿件'
const hash = bytes => createHash('sha256').update(bytes).digest('hex')
const lf = text => text.replace(/\r\n?/g, '\n')
const role = (scope,kind,name) => scope.getByRole(kind,{name,exact:true})
const button = (scope,name) => role(scope,'button',name)

function fixtures() {
  const valid = (name,encoding,parts) => {
    const text = (encoding==='UTF-8' ? '' : '\ufeff') + parts.join('')
    const data = Buffer.from(text,encoding.startsWith('UTF-16') ? 'utf16le' : 'utf8')
    if (encoding==='UTF-16 BE') data.swap16()
    return {name,encoding,parts,data}
  }
  return [
    {name:'截断.txt',data:Buffer.from([0xff,0xfe,0x41]),error:'无法完整解码稿件'},
    {name:'控制字符.md',data:Buffer.from('# 来信\n甲\0乙'),error:'稿件含有空字符'},
    {name:'超限.txt',data:Buffer.alloc(8*1024*1024+1,0x61),error:'文件或解码后的正文超过 8 MiB'},
    {name:'错误格式.csv',data:Buffer.from('甲,乙'),error:'请选择扩展名'},
    valid('初稿.txt','UTF-8',['第一章 初见\r\n　𠮷 e\u0301  \r\n','第二章 晨雾\n上岸。\n']),
    valid('雪夜.TXT','UTF-8 BOM',['第一章 初雪\n  等雪。  \n\n','第二章 灯下\r\n等灯。\r\n']),
    valid('春分.markdown','UTF-16 BE',['# 渡口\r\n一只小船。𠮷\r\n','# 来信\n　开门。\n']),
    valid('退潮之前.md','UTF-16 LE',['# 河堤上的信箱\r\n　末班船离岸时，灯塔闪了三下。\n\r\n',
      '# 回信\r林遥把信装进旧船票，写下明天的潮汐。\r\n']),
  ]
}

// No existing directory, link or replacement file can become a fixture.
async function prepare(ctx,files) {
  assert.equal(ctx.evidence.mode,'manuscript-picker')
  assert.equal(basename(ctx.root),'vss-writing-'+ctx.evidence.exercise)
  await ctx.verifyFixture()
  const dir=join(ctx.root,'合成稿件')
  await mkdir(dir)
  const ids=new Map()
  async function check(path,directory) {
    const stat=await lstat(path,{bigint:true})
    assert.ok(directory ? stat.isDirectory() : stat.isFile() && stat.nlink===1n)
    assert.equal((await realpath(path)).toLowerCase(),path.toLowerCase())
    const id=String(stat.dev)+'/'+stat.ino
    if (!ids.has(path)) ids.set(path,id)
    assert.equal(ids.get(path),id)
  }
  await check(dir,true)
  for (const {name,data} of files) {
    assert.equal(basename(name),name)
    const path=join(dir,name)
    await writeFile(path,data,{flag:'wx'})
    await check(path,false)
  }
  return async ({name,data})=>{
    await ctx.verifyFixture()
    await check(dir,true)
    assert.deepEqual((await readdir(dir)).sort(),files.map(file=>file.name).sort())
    const path=join(dir,name)
    await check(path,false)
    assert.equal(hash(await readFile(path)),hash(data))
  }
}

async function review(page,dialog,{name,encoding,parts,data}) {
  const work=role(dialog,'textbox','作品名称')
  await work.waitFor()
  assert.equal(await work.inputValue(),basename(name,extname(name)))
  assert.ok((await dialog.textContent()).includes(name+' · '+encoding+' · '+data.length+' 字节'))
  const mode=role(dialog,'combobox','分章方式')
  assert.equal(await mode.inputValue(),/\.txt$/i.test(name)?'chinese':'markdown')
  assert.ok(await role(dialog,'checkbox','在正文保留标题行').isChecked())
  const rows=role(dialog,'group','预览目录').getByRole('button')
  await rows.nth(1).waitFor()
  assert.equal(await rows.count(),parts.length)
  for (const [i,part] of parts.entries()) {
    const row=rows.nth(i)
    assert.equal(await row.getAttribute('title'),part.split(/[\r\n]/)[0].replace(/^# /,''))
    await row.click()
    assert.equal(lf(await role(dialog,'region','本章正文预览').textContent()),lf(part))
  }
  await button(dialog,'查看原稿').click()
  const original=role(page,'dialog','查看原稿')
  const area=role(original,'textbox','原稿全文')
  assert.ok(await area.evaluate(el=>el.readOnly))
  assert.equal(await area.inputValue(),lf(parts.join('')))
  await button(original,'返回核对').click()
}

async function verifyImport(ctx,before,parts) {
  // Textareas use LF, independently verify raw CR, LF and CRLF in SQLite.
  const disk=await readDisk(ctx)
  assert.equal(disk.works.length,2)
  assert.equal(disk.documents.length,2)
  assert.equal(disk.chapters.length,3)
  assert.deepEqual(disk.works.find(([id])=>id===before.works[0][0]),before.works[0])
  assert.deepEqual(disk.documents.find(([id])=>id===before.documents[0][0]),before.documents[0])
  assert.deepEqual(disk.chapters.find(ch=>ch.id===before.chapters[0].id),before.chapters[0])
  const [work]=disk.works.find(([,name])=>name==='退潮之前')
  const [doc]=disk.documents.find(([,owner])=>owner===work)
  assert.deepEqual(disk.chapters.filter(ch=>ch.document===doc).map(ch=>[ch.title,ch.text,ch.archived]),
    [['河堤上的信箱',parts[0],false],['回信',parts[1],false]])
  assert.equal(disk.receipts.filter(r=>r.kind==='work.import').length,1)
  assert.ok(!JSON.stringify(disk.receipts).includes('合成稿件'))
  await ctx.page.waitForFunction(text=>document.querySelector('textarea.prose')?.value===text,lf(parts[0]))
  assert.equal(await ctx.page.getByLabel('当前作品',{exact:true}).inputValue(),doc)
  assert.equal(await ctx.draft().inputValue(),lf(parts[0]))
  return disk
}

// The second launch exports the re-opened chapters, not the picker buffer.
// Only the empty, dedicated delivery directory of this exercise is eligible.
async function verifyDelivery(ctx,parts) {
  const page=ctx.page
  const dir=join(ctx.root,'副本')
  const name='退潮之前合稿.txt'
  const original=Buffer.from(parts.join(''),'utf8')
  assert.equal(original.length,135)
  assert.equal(dir,ctx.exportsDir)
  let identity
  const folder=async()=>{
    await ctx.verifyFixture()
    const info=await lstat(dir,{bigint:true})
    assert.ok(info.isDirectory() && !info.isSymbolicLink())
    assert.equal((await realpath(dir)).toLowerCase(),dir.toLowerCase())
    identity??=[info.dev,info.ino]
    assert.deepEqual([info.dev,info.ino],identity)
  }
  await folder()
  assert.deepEqual(await readdir(dir),[])
  const modal=role(page,'dialog','导出作品')
  const compare=state=>modal.locator('.export-comparison[data-state="'+state+'"]')
  const setup=async()=>{
    await page.getByTestId('open-export').click()
    await role(modal,'combobox','导出格式').selectOption('txt')
    const exact=role(modal,'checkbox','原样拼接正文')
    assert.ok(!await exact.isChecked())
    await exact.check()
    await role(modal,'textbox','文件名').fill('退潮之前合稿')
    await modal.locator('[data-testid=export-summary][data-source-hash]').waitFor()
    assert.equal(await modal.getByTestId('export-files').locator('li').textContent(),name)
    assert.equal(await modal.getByTestId('verbatim-bytes').textContent(),'135 字节')
    assert.equal(await modal.locator('.export-checksum code').textContent(),hash(original))
    assert.equal(lf(await modal.getByTestId('export-sample').textContent()),lf(original.toString('utf8')))
    await folder()
    await ctx.folderDialog(button(modal,'选择文件夹'),'选择作品导出文件夹',dir)
    const destination=modal.locator('.export-destination .export-path[title]')
    await destination.waitFor()
    assert.equal((await destination.textContent()).replace(/^\\\\\?\\/,'').toLowerCase(),dir.toLowerCase())
    await folder()
  }
  await setup()
  await compare('absent').waitFor()
  assert.deepEqual(await readdir(dir),[])
  await button(modal,'开始导出').click()
  await role(modal,'heading','导出完成').waitFor({timeout:60000})
  await modal.getByText(/已写入 1 个文件，共 135 字节/).waitFor()
  assert.equal(await modal.locator('.export-receipt .export-checksum code').textContent(),hash(original))
  await button(modal,'关闭').click()
  await modal.waitFor({state:'hidden'})
  await folder()
  assert.deepEqual(await readdir(dir),[name])
  const path=join(dir,name)
  const stat=await lstat(path,{bigint:true})
  assert.ok(stat.isFile() && !stat.isSymbolicLink() && stat.nlink===1n)
  assert.equal((await realpath(path)).toLowerCase(),path.toLowerCase())
  const bytes=await readFile(path)
  assert.deepEqual(bytes,original)
  // Compare the existing file in place. Do not consent to replacement.
  const chapterId=await ctx.draft().evaluate(el=>{
    el.focus()
    el.setSelectionRange(0,0)
    return el.dataset.document
  })
  assert.ok(chapterId)
  await setup()
  const locate=button(modal,'定位首处差异')
  const info=modal.getByTestId('export-difference-info')
  const review=modal.getByTestId('export-review-text')
  const mark=review.locator('mark[data-testid=export-difference-mark]')
  const verify=async (state,expected)=>{
    await compare(state).waitFor()
    assert.equal(await modal.getByTestId('verbatim-bytes').textContent(),expected.length+' 字节')
    assert.equal(await modal.locator('.export-checksum code').textContent(),hash(expected))
    assert.ok(!await role(modal,'checkbox','确认替换现有文件').isChecked())
    assert.ok(await button(modal,'开始导出').isDisabled())
    if(state==='match') {
      assert.equal(await locate.count(),0)
      assert.equal(await info.count(),0)
      assert.equal(await mark.count(),0)
    }
  }
  await verify('match',original)
  await button(modal,'当前章节').click()
  const chapter=Buffer.from(parts[0],'utf8')
  assert.equal(chapter.length,70)
  assert.deepEqual(chapter,bytes.subarray(0,chapter.length))
  await verify('different',chapter)
  await locate.click()
  await mark.waitFor({state:'attached'})
  const label=await info.textContent()
  const firstDifference={
    kind:await info.getAttribute('data-kind'),
    byte:Number(label.match(/第 (\d+) 字节/u)?.[1]),
    line:Number(label.match(/第 (\d+) 行第/u)?.[1]),
    column:Number(label.match(/行第 (\d+) 列/u)?.[1]),
  }
  assert.deepEqual(firstDifference,{kind:'existingLonger',byte:71,line:4,column:1})
  assert.equal(await review.textContent(),parts[0])
  assert.equal(await mark.textContent(),'')
  assert.equal(await mark.evaluate(el=>{
    const range=document.createRange()
    range.selectNodeContents(el.closest('pre'))
    range.setEndBefore(el)
    return range.toString()
  }),parts[0])
  assert.ok(!await role(modal,'checkbox','确认替换现有文件').isChecked())
  assert.ok(await button(modal,'开始导出').isDisabled())
  await button(modal,'返回设置').click()
  await button(modal,'整部作品').click()
  await verify('match',original)

  // The existing file continues with chapter 2. Return to the end of the
  // selected first chapter, then resume those settings with no folder grant.
  await button(modal,'当前章节').click()
  await verify('different',chapter)
  await locate.click()
  await mark.waitFor({state:'attached'})
  assert.equal(await info.getAttribute('data-kind'),'existingLonger')
  await button(modal,'回正文修改').click()
  await modal.waitFor({state:'hidden'})
  await page.waitForFunction(id=>{
    const field=document.activeElement
    return field?.matches('textarea.prose') && !field.readOnly && field.dataset.document===id
  },chapterId)
  await page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done))))
  const caret=lf(parts[0]).length
  assert.equal(caret,26)
  assert.deepEqual(await ctx.draft().evaluate(el=>[el===document.activeElement,el.value,el.selectionStart,el.selectionEnd]),
    [true,lf(parts[0]),caret,caret])
  await button(page,'继续核对 TXT').click()
  await modal.locator('[data-testid=export-summary][data-source-hash]').waitFor()
  assert.ok(await role(modal,'checkbox','原样拼接正文').isChecked())
  assert.equal(await modal.getByTestId('export-files').locator('li').textContent(),name)
  assert.equal(await modal.getByTestId('verbatim-bytes').textContent(),'70 字节')
  assert.equal(await modal.locator('.export-checksum code').textContent(),hash(chapter))
  assert.equal(await modal.locator('.export-destination .export-path[title]').count(),0)
  assert.equal(await role(modal,'checkbox','确认替换现有文件').count(),0)
  assert.equal(await locate.count(),0)
  assert.ok(await button(modal,'开始导出').isDisabled())
  await button(modal,'关闭').click()
  await modal.waitFor({state:'hidden'})
  await folder()
  assert.deepEqual(await readdir(dir),[name])
  const after=await lstat(path,{bigint:true})
  assert.ok(after.isFile() && !after.isSymbolicLink() && after.nlink===1n)
  assert.deepEqual([after.dev,after.ino,after.mtimeNs],[stat.dev,stat.ino,stat.mtimeNs])
  assert.deepEqual(await readFile(path),bytes)
  return {name,bytes:bytes.length,sha256:hash(bytes),comparedWithoutReplacement:true,firstDifference,
    editorCaret:caret,resumedWithoutFolder:true}
}

// Reuse the UTF-16 original, not the previously exported UTF-8 copy. A
// project-level match and a chapter-only insertion must leave both intact.
async function compareOriginal(ctx,file,select) {
  const {page}=ctx
  const dialog=role(page,'dialog','对照外部稿')
  const choose=button(dialog,'选择对照稿')
  const chapterId=await ctx.draft().getAttribute('data-document')
  await ctx.button('文件').click()
  await role(page,'menuitem','对照外部稿').click()
  await choose.waitFor()
  await select(file,choose)
  await dialog.locator('[data-testid=file-comparison][data-state=match]').waitFor()
  assert.match(await dialog.innerText(),/UTF-16 LE/)
  assert.equal(await button(dialog,'回正文修改').count(),0)
  await button(dialog,'当前章节').click()
  assert.equal(await dialog.getByTestId('file-comparison').count(),0)
  await select(file,choose)
  await dialog.locator('[data-testid=file-comparison][data-state=different]').waitFor()
  assert.equal(await dialog.getByTestId('file-current-mark').textContent(),'')
  assert.equal(await dialog.getByTestId('file-other-mark').textContent(),file.parts[1])
  await button(dialog,'回正文修改').click()
  await button(page,'继续对照').waitFor()
  await page.waitForFunction(id=>{
    const el=document.activeElement
    return el?.matches('textarea.prose') && !el.readOnly && el.dataset.document===id &&
      el.selectionStart===el.value.length && el.selectionStart===el.selectionEnd
  },chapterId)
  const caret=await ctx.draft().evaluate(el=>el.selectionStart)
  assert.equal(caret,26)
  assert.equal(await ctx.draft().inputValue(),lf(file.parts[0]))
  await button(page,'继续对照').click()
  await choose.waitFor()
  assert.equal(await dialog.getByTestId('file-comparison').count(),0)
  await select(file,choose)
  await dialog.locator('[data-testid=file-comparison][data-state=different]').waitFor()
  assert.equal(await dialog.getByTestId('file-other-mark').textContent(),file.parts[1])
  const keep=role(dialog,'checkbox','继续对照时沿用此稿')
  assert.ok(!await keep.isChecked())
  await keep.check()
  await button(dialog,'回正文修改').click()
  await button(page,'结束对照').waitFor()
  await button(page,'继续对照').click()
  await dialog.locator('[data-testid=file-comparison][data-state=different]').waitFor()
  assert.match(await dialog.innerText(),/上次选稿副本/u)
  assert.ok(await keep.isChecked())
  assert.equal(await dialog.getByTestId('file-current-mark').textContent(),'')
  assert.equal(await dialog.getByTestId('file-other-mark').textContent(),file.parts[1])
  await button(dialog,'保留原文').click()
  await dialog.locator('[data-testid=file-comparison][data-state=reviewed]').waitFor()
  assert.match(await dialog.innerText(),/已核对全部差异/u)
  assert.doesNotMatch(await dialog.innerText(),/正文一致/u)
  await button(dialog,'查看已保留').click()
  assert.equal(await dialog.getByTestId('file-other-mark').textContent(),file.parts[1])
  await button(dialog,'恢复待核对').click()
  await button(dialog,'保留原文').waitFor()
  // Locate the original gap, preview a third wording and abandon it.
  // There must be no extra native picker, save or change of selection.
  await button(dialog,'差异目录').click()
  const list=role(page,'dialog','差异目录')
  const search=role(list,'searchbox','查找差异')
  await search.fill('#1')
  assert.equal(await role(list,'region','外部稿片段').locator('mark').textContent(),file.parts[1])
  await search.press('Enter')
  await list.waitFor({state:'hidden'})
  await button(dialog,'自行改写').click()
  const compose=role(page,'dialog','自行改写此处')
  const field=role(compose,'textbox','改写内容')
  assert.equal(await field.inputValue(),lf(file.parts[1]))
  const wording='岸边只剩一封信。'
  await field.fill(wording)
  await button(compose,'预览改写').click()
  const review=role(page,'dialog','确认改写此处')
  assert.equal(await role(review,'region','改写前正文').locator('mark').textContent(),'')
  assert.equal(await role(review,'region','改写后正文').locator('mark').textContent(),wording)
  await button(review,'取消').click()
  await review.waitFor({state:'hidden'})
  assert.ok(await keep.isChecked())
  assert.equal(await dialog.getByTestId('file-current-mark').textContent(),'')
  assert.equal(await dialog.getByTestId('file-other-mark').textContent(),file.parts[1])
  await button(dialog,'关闭').click()
  await dialog.waitFor({state:'hidden'})
  assert.equal(await button(page,'继续对照').count(),0)
  assert.equal(await button(page,'结束对照').count(),0)
  assert.equal(await ctx.draft().inputValue(),lf(file.parts[0]))
  return {file:file.name,wholeMatch:true,editorCaret:caret,explicitPicks:3,resumedFromCopy:true,
    keptAndRestored:true,directoryLocated:true,rewriteCancelled:true}
}

// Start from the saved imported work. Recover a single local change from a
// fresh pick, without writing to the original or the exported TXT copy.
async function adoptOriginal(ctx,before,file,select) {
  const {page}=ctx
  const [first,second]=file.parts
  const revised=first.replace('三下','四下')
  const at=lf(first).indexOf('三下')
  assert.ok(at>=0 && revised!==first)
  const save=async parts=>{
    await ctx.draft().press('Control+s')
    await page.locator('.save-state.clean').waitFor()
    return verifyImport(ctx,before,parts)
  }
  await ctx.draft().evaluate((el,offset)=>{
    el.focus()
    el.setSelectionRange(offset,offset+1)
  },at)
  await page.keyboard.insertText('四')
  const edited=await save([revised,second])
  const doc=await page.getByLabel('当前作品',{exact:true}).inputValue()
  const revision=disk=>disk.documents.find(([id])=>id===doc)[2]
  const dialog=role(page,'dialog','对照外部稿')
  const prompt=role(page,'dialog','确认采纳此处')
  const choose=button(dialog,'选择对照稿')
  await ctx.button('文件').click()
  await role(page,'menuitem','对照外部稿').click()
  await choose.waitFor()
  await select(file,choose)
  await button(dialog,'采纳此处').click()
  await prompt.waitFor()
  assert.deepEqual(await prompt.locator('mark').allTextContents(),['四','三'])
  assert.deepEqual(await readDisk(ctx),edited)
  await button(prompt,'确认采纳').click()
  await button(page,'撤销采纳').waitFor()
  await page.waitForFunction(offset=>{
    const el=document.activeElement
    return el?.matches('textarea.prose') && !el.readOnly && el.selectionStart===offset &&
      el.selectionEnd===offset+1 && el.value[offset]==='三'
  },at)
  const restored=await save(file.parts)
  assert.equal(revision(restored),revision(edited)+1)
  await button(page,'继续对照').click()
  await choose.waitFor()
  assert.equal(await dialog.getByTestId('file-comparison').count(),0)
  await select(file,choose)
  await dialog.locator('[data-testid=file-comparison][data-state=match]').waitFor()
  await button(dialog,'关闭').click()
  await dialog.waitFor({state:'hidden'})
  return {restored,result:{from:'四',to:'三',explicitPicks:2,matched:true}}
}

export async function run(ctx) {
  await ctx.launch()
  await ctx.createProject()
  const files=fixtures()
  const verify=await prepare(ctx,files)
  const before=await readDisk(ctx)
  assert.equal(before.works.length,1)
  assert.equal(before.documents.length,1)
  assert.equal(before.chapters.length,1)
  assert.equal(before.chapters[0].text,'')
  const {page}=ctx
  const dialog=role(page,'dialog','导入文稿')
  const open=async()=>{
    await ctx.button('文件').click()
    await role(page,'menuitem','导入文稿').click()
    await dialog.waitFor()
  }
  const picker=button(dialog,'选择文件')
  const select=async (file,control=picker)=>{
    if (file) await verify(file)
    const task=file ? ctx.nativeControl('manuscript',title,undefined,false,['-ManuscriptName',file.name])
      : ctx.nativeControl('cancel',title)
    await Promise.all([control.click({timeout:120000}),task.completed])
    if (file) await verify(file)
  }
  await open()
  const paste=role(dialog,'textbox','粘贴正文')
  const draft='保留这段粘贴文本。'
  await paste.fill(draft)
  await select()
  await picker.waitFor()
  assert.equal(await paste.inputValue(),draft)
  assert.equal(await dialog.getByRole('alert').count(),0)
  for (const file of files.filter(file=>file.error)) {
    await select(file)
    await picker.waitFor()
    const alert=await dialog.getByRole('alert').textContent()
    assert.ok(alert.includes(file.error) && !alert.includes('合成稿件'))
    assert.equal(await paste.inputValue(),draft)
    assert.equal(await role(dialog,'textbox','作品名称').count(),0)
  }
  assert.deepEqual(await readDisk(ctx),before)
  await ctx.pass('Cancel and four refused files preserved the paste buffer and project')
  await paste.fill('')
  const final=files.at(-1)
  for (const file of files.filter(file=>file.parts)) {
    await select(file)
    await review(page,dialog,file)
    if (file===final) break
    await button(dialog,'取消').click()
    await button(role(page,'dialog','放弃导入'),'放弃导入').click()
    await dialog.waitFor({state:'hidden'})
    assert.deepEqual(await readDisk(ctx),before)
    await open()
  }
  await button(dialog,'导入为新作品').click()
  const confirm=button(role(page,'dialog','确认导入'),'确认导入')
  await confirm.waitFor()
  assert.deepEqual(await readDisk(ctx),before)
  await ctx.pass('Four encodings, every chapter and original text checked before a single write')
  await confirm.click()
  await dialog.waitFor({state:'hidden'})
  const imported=await verifyImport(ctx,before,final.parts)
  await ctx.closeWindow()
  await ctx.launch()
  await ctx.openProject()
  assert.deepEqual(await verifyImport(ctx,before,final.parts),imported)
  const verbatim=await verifyDelivery(ctx,final.parts)
  await ctx.pass('Reopened chapters published as one UTF-8 file with no inserted separators, BOM or headings')
  await ctx.pass('Located the end of the 70-byte chapter at byte 71, then matched the unchanged 135-byte TXT again')
  await ctx.pass('Returned to the chapter end in the editor and resumed a 70-byte preview without a folder')
  const external=await compareOriginal(ctx,final,select)
  assert.deepEqual(await readDisk(ctx),imported)
  await ctx.pass('Matched the UTF-16 original, located the missing second chapter and rechecked without a write')
  const {restored,result:adoption}=await adoptOriginal(ctx,before,final,select)
  assert.deepEqual(await readdir(ctx.exportsDir),[verbatim.name])
  assert.equal(hash(await readFile(join(ctx.exportsDir,verbatim.name))),verbatim.sha256)
  await ctx.pass('Adopted one original glyph from a fresh pick, verified the raw chapters and matched again')
  await ctx.closeWindow()
  assert.deepEqual(await readDisk(ctx),restored)
  for (const file of files) await verify(file)
  ctx.evidence.manuscriptPicker={files:files.map(({name,data})=>({name,bytes:data.length,sha256:hash(data)})),
    originalWorkUnchanged:true,importReceipts:1,chapters:2,reopened:true,verbatim,external,adoption}
  await ctx.pass('The same first chapter reopened, SQLite preserved raw line endings and every source stayed unchanged')
}
