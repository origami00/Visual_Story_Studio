// Drive the real client, Unicode decoder, save service, history and SQLite.
// Replace the chooser with a fixed UTF-16 LE draft and a UTF-8 revision.
import assert from 'node:assert/strict'
import { mkdir, writeFile } from 'node:fs/promises'
import { mkdtempSync, readdirSync, realpathSync, rmdirSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { reader } from './fixture-disk.mjs'
import { verifyImportDisk } from './import-disk.mjs'
import { runStudio } from './studio-native.mjs'

const out=process.env.VSS_IMPORT_EVIDENCE_DIR
if (out) await mkdir(out)
const original=['# 河堤上的信箱\r\n　末班船离岸时，灯塔闪了三下。\n\r\n','# 回信\r林遥把信装进旧船票，写下明天的潮汐。\r\n']
const titles=['雾灯','回信']
const display=text=>text.replace(/\r\n?/g,'\n')
const root=realpathSync(mkdtempSync(join(tmpdir(),'vss-import-')))
try {
  await runStudio(async({page,request,open,commands,schema})=>{
    const inspect=reader(root)
    const [{id:projectId}]=(await request('list_projects',{})).value
    const read=async()=>{
      const result=await request('refresh_project',{projectId})
      assert.equal(result.error,undefined)
      assert.deepEqual(result.value.drafts,[])
      assert.deepEqual(result.value.creativeDrafts??[],[])
      return result.value.works
    }
    const role=(role,name,where=page)=>where.getByRole(role,{name,exact:true})
    const btn=(name,where)=>role('button',name,where)
    const field=name=>role('textbox',name)
    const area=field('正文')
    const dlg=role('dialog','导入文稿')
    const row=page.locator('.chapter-select')
    const stable=()=>page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
    async function snap(name) {
      if (!out) return
      await page.mouse.move(4,4)
      await page.evaluate(()=>document.fonts.ready)
      await stable()
      await page.screenshot({path:join(out,name+'.png'),animations:'disabled'})
    }
    const focus=async id=>{
      await page.waitForFunction(id=>{
        const el=document.activeElement
        return el?.matches('textarea.prose') && !el.readOnly && el.dataset.document===id
      },id)
    }
    const reopen=async()=>{
      await page.evaluate(()=>window.synthetic.close())
      await page.waitForFunction(()=>window.synthetic.closed)
      await open()
    }
    await page.setViewportSize({width:1280,height:800})
    const previous='这是已有作品的最后一句。'
    await area.fill(previous)
    await btn('文件').click()
    await role('menuitem','导入文稿').click()
    await btn('选择文件').waitFor()
    const [existing]=await read()
    assert.equal(existing.chapters[0].text,previous)
    assert.equal(existing.title,'远山')
    await snap('01-choose')

    await page.evaluate(()=>{
      const bridge=window.testCommand
      window.sent=[]
      window.testCommand=async(cmd,args)=>{
        if(cmd==='choose_manuscript_source') window.pick=structuredClone(args)
        if(cmd==='import_manuscript') window.sent.push(structuredClone(args))
        return bridge(cmd,args)
      }
    })
    await btn('选择文件').click()
    await btn('第 2 章 · 回信').waitFor()
    assert.deepEqual(await page.evaluate(()=>window.pick),{projectId})
    assert.equal(await field('作品名称').inputValue(),'退潮之前')
    assert.equal(await role('combobox','分章方式').inputValue(),'markdown')
    assert.match(await dlg.innerText(),/UTF-16 LE/)
    const preview=role('region','本章正文预览')
    const keep=role('checkbox','在正文保留标题行')
    assert.equal(await keep.isChecked(),true)
    assert.equal(await preview.textContent(),display(original[0]))
    await snap('02-review')
    await btn('第 2 章 · 回信').click()
    assert.equal(await preview.textContent(),display(original[1]))
    await btn('并回正文').click()
    assert.equal(await preview.textContent(),display(original.join('')))
    await snap('03-join')
    await btn('撤销并回').click()
    await btn('第 1 章 · 河堤上的信箱').click()
    await keep.uncheck()
    assert.equal(await preview.textContent(),display(original[0].slice(original[0].indexOf('　'))))
    await snap('04-strip')
    await keep.check()
    await field('章节名称').fill(titles[0])
    await btn('第 1 章 · 雾灯').waitFor()
    await btn('返回选稿').click()
    await btn('继续核对').click()
    assert.equal(await field('章节名称').inputValue(),titles[0])
    assert.equal(await preview.textContent(),display(original[0]))
    await btn('查看原稿').click()
    assert.equal(await field('原稿全文').inputValue(),display(original.join('')))
    await btn('返回核对').click()
    await snap('05-rename')
    await btn('导入为新作品').click()
    await btn('确认导入').waitFor()
    assert.deepEqual(await read(),[existing])
    await snap('06-confirm')
    await btn('确认导入').click()
    await dlg.waitFor({state:'detached'})
    const sent=await page.evaluate(()=>window.sent)
    assert.equal(sent.length,1)
    const command=sent[0].request.commandId
    assert.deepEqual(sent[0],{projectId,request:{commandId:command,name:'退潮之前',
      chapters:original.map((text,i)=>({title:titles[i],text}))}})
    const disk={}
    let identities
    async function verify(stage,revision,bodies) {
      const works=await read()
      assert.equal(works.length,2)
      assert.deepEqual(works.find(w=>w.id===existing.id),existing)
      const work=works.find(w=>w.id!==existing.id)
      assert.equal(work.title,'退潮之前')
      assert.equal(work.sectioned,true)
      assert.equal(work.revision,revision)
      assert.deepEqual(work.chapters.map(c=>[c.title,c.text,c.archived]),titles.map((t,i)=>[t,bodies[i],false]))
      const ids=[work.id,work.documentId,...work.chapters.map(c=>c.id)]
      assert.equal(new Set(ids).size,4)
      identities??=ids
      assert.deepEqual(ids,identities)
      disk[stage]=verifyImportDisk(inspect,work,command)
    }
    await verify('imported',1,original)
    const [,,first,second]=identities
    await focus(first)
    assert.equal(await area.inputValue(),display(original[0]))
    assert.deepEqual(await row.evaluateAll(rows=>rows.map(el=>el.dataset.chapterId)),[first,second])
    await snap('07-writing')
    await row.nth(1).click()
    await focus(second)
    assert.equal(await area.inputValue(),display(original[1]))
    await snap('08-reply')
    await row.first().click()
    await focus(first)
    const revised=[original[0].replace('三下','四下'),original[1]]
    await area.evaluate(el=>{
      const at=el.value.indexOf('三下')
      el.setSelectionRange(at,at+1)
    })
    await page.keyboard.insertText('四')
    await reopen()
    await focus(first)
    await verify('reopened',2,revised)
    assert.equal(await area.inputValue(),display(revised[0]))
    await snap('09-reopened')
    await btn('版本历史').click()
    const initial=page.getByTestId('history-row').filter({hasText:'导入初稿'})
    await initial.click()
    assert.equal(await initial.count(),1)
    await page.getByTestId('history-restore').and(page.locator(':enabled')).waitFor()
    assert.equal(display(await page.getByTestId('history-preview').textContent()),display(original[0]))
    await verify('preview',2,revised)
    await snap('10-history')
    await page.getByTestId('history-restore').click()
    const restore=role('dialog','恢复历史版本')
    await restore.waitFor()
    await snap('11-restore')
    await restore.getByTestId('history-confirm').click()
    await restore.waitFor({state:'detached'})
    await page.waitForFunction(value=>document.querySelector('textarea.prose')?.value===value,display(original[0]))
    await verify('restored',3,original)
    await reopen()
    await verify('final',3,original)
    assert.equal(await area.inputValue(),display(original[0]))
    // Compare a short revision from the writing view. Check that navigating
    // and reselecting alone leave both chapters untouched.
    const revision=original.join('').replace('三下','四下').replace('明天','明早')
    const fileName='退潮之前校订.txt'
    let picks=0
    await page.exposeFunction('readRevision',async args=>{
      assert.deepEqual(args,{projectId})
      const decoded=await request('choose_manuscript_source',{projectId,testManuscriptUtf8:revision})
      assert.equal(decoded.error,undefined)
      assert.equal(decoded.value.encoding,'UTF-8')
      assert.equal(decoded.value.text,revision)
      assert.equal(decoded.value.bytes,135)
      picks++
      return {value:{...decoded.value,fileName}}
    })
    await page.evaluate(()=>{
      const call=window.testCommand
      window.testCommand=(cmd,args)=>cmd==='choose_manuscript_source'?window.readRevision(args):call(cmd,args)
    })
    const panel=role('dialog','对照外部稿')
    const compare=async (a,b)=>{
      await panel.locator('[data-testid=file-comparison][data-state=different]').waitFor()
      assert.equal(await panel.getByTestId('file-current-mark').textContent(),a)
      assert.equal(await panel.getByTestId('file-other-mark').textContent(),b)
    }
    await btn('文件').click()
    await role('menuitem','对照外部稿').click()
    await btn('选择对照稿',panel).waitFor()
    await snap('13-short-choose')
    await btn('选择对照稿',panel).click()
    await compare('三','四')
    await snap('14-short-first')
    await btn('下一处',panel).click()
    await compare('天','早')
    assert.ok(await btn('下一处',panel).isDisabled())
    await snap('15-short-second')
    await btn('回正文修改',panel).click()
    await focus(second)
    await page.waitForFunction(()=>document.activeElement.value.slice(
      document.activeElement.selectionStart,document.activeElement.selectionEnd)==='天')
    await snap('16-short-edit')
    await btn('继续对照').click()
    await btn('选择对照稿',panel).waitFor()
    assert.equal(picks,1)
    await btn('选择对照稿',panel).click()
    await compare('三','四')
    assert.equal(picks,2)
    await verify('compared',3,original)

    // P0-06-APPLY-CHANGE. Choose the second difference first. Check the raw
    // SQLite chapters after save, undo, redo, and the final independent open.
    const prompt=role('dialog','确认采纳此处')
    const review=async (before,after)=>{
      await btn('采纳此处',panel).click()
      await prompt.waitFor()
      assert.deepEqual(await prompt.locator('mark').allTextContents(),[before,after])
      assert.ok(await btn('取消',prompt).evaluate(el=>document.activeElement===el))
    }
    const savedSelection=async (chapter,selected)=>{
      await focus(chapter)
      await page.waitForFunction(expected=>{
        const el=document.activeElement
        return el?.matches('textarea.prose') && el.value.slice(el.selectionStart,el.selectionEnd)===expected
      },selected)
      await area.press('Control+s')
      await page.locator('.save-state.clean').waitFor()
    }
    const resume=async seen=>{
      await btn('继续对照').click()
      await btn('选择对照稿',panel).waitFor()
      assert.equal(picks,seen)
      assert.equal(await panel.getByTestId('file-comparison').count(),0)
      await btn('选择对照稿',panel).click()
    }
    const partial=[original[0],original[1].replace('明天','明早')]
    const complete=[revised[0],partial[1]]
    assert.equal(complete.join(''),revision)
    await page.keyboard.press('F7')
    await compare('天','早')
    await review('天','早')
    assert.equal(await role('region','采纳前正文',prompt).textContent(),display(original[1]))
    assert.equal(await role('region','采纳后正文',prompt).textContent(),display(partial[1]))
    await snap('17-short-preview')
    await btn('确认采纳',prompt).click()
    await savedSelection(second,'早')
    await verify('adopted',4,partial)
    await snap('18-short-adopted')
    await btn('撤销采纳').click()
    await savedSelection(second,'天')
    await verify('undone',5,original)
    await snap('19-short-undone')
    await btn('重做采纳').click()
    await savedSelection(second,'早')
    await verify('redone',6,partial)
    await resume(2)
    await compare('三','四')
    assert.ok(await btn('下一处',panel).isDisabled())
    await snap('20-short-remaining')
    await review('三','四')
    await btn('确认采纳',prompt).click()
    await savedSelection(first,'四')
    await verify('complete',7,complete)
    await resume(3)
    await panel.locator('[data-testid=file-comparison][data-state=match]').waitFor()
    assert.equal(picks,4)
    assert.equal(await btn('采纳此处',panel).count(),0)
    await snap('21-short-match')
    await btn('关闭',panel).click()
    await panel.waitFor({state:'hidden'})
    await reopen()
    await verify('afterReopen',7,complete)
    assert.equal(await btn('撤销采纳').count(),0)
    assert.equal(await btn('继续对照').count(),0)
    assert.equal(await area.inputValue(),display(complete[0]))
    await snap('22-short-reopened')
    await btn('总览').click()
    await page.locator('.work-list li').nth(1).waitFor()
    await snap('12-overview')
    const counts=Object.fromEntries([...new Set(commands)].map(cmd=>[cmd,commands.filter(c=>c===cmd).length]))
    assert.equal(counts.import_manuscript,1)
    assert.equal(counts.choose_manuscript_source,1)
    assert.equal(counts.restore_version,1)
    assert.ok(!counts.create_work && !counts.edit_chapters && !counts.write_export)
    assert.equal(await page.evaluate(()=>/末班船|潮汐/.test(JSON.stringify([localStorage,sessionStorage]))),false)
    if(out) await writeFile(join(out,'trial.json'),JSON.stringify({schema,client:process.env.VSS_STUDIO_DIST==='1'?'dist':'source',
      original,titles,reopens:3,counts,disk,reference:{fileName,revision,picks}},null,2)+'\n',{flag:'wx'})
    console.log('PASS UTF-16 import, restore, two independent adoptions, undo, redo, match, three reopens and eleven SQLite reads')
  },{timeoutMs:30000,serviceTemp:root})
} finally {
  if (!readdirSync(root).length) rmdirSync(root)
}
