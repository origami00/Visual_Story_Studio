// The Chromium client and Windows use the same editorial journey. Here
// only the synthetic Rust service owns the project. No file picker or write
// token is available to the preview.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, lstatSync, mkdtempSync, readdirSync, realpathSync, rmdirSync } from 'node:fs'
import { mkdir, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { runStudio } from './studio-native.mjs'
import { runEditorialJourney } from './editorial-flow.mjs'
import { chapters, repeat, note, closing } from './editorial-sample.mjs'

const out = process.env.VSS_EDITORIAL_EVIDENCE_DIR
if (out) await mkdir(out)

// Confine the independent reader to the child's single disposable database.
// Refuse redirected directories, hard links or a different file on reopen.
function reader(root) {
  const files = readdirSync(root,{withFileTypes:true}).filter(e=>e.isDirectory())
    .map(e=>join(root,e.name,'data','project.sqlite3')).filter(file=>existsSync(file))
  assert.equal(files.length,1)
  const [file]=files
  const identity=lstatSync(file,{bigint:true})
  return lines=>{
    const stat=lstatSync(file,{bigint:true})
    assert.ok(stat.isFile() && stat.nlink===1n)
    assert.deepEqual([stat.dev,stat.ino],[identity.dev,identity.ino])
    assert.equal(realpathSync(file),file)
    return execFileSync(process.platform==='win32'?'python':'python3',
      ['-I','-B','-c',lines.join('\n'),file],{encoding:'utf8',timeout:30000,windowsHide:true}).trim()
  }
}

const folder=realpathSync(mkdtempSync(join(tmpdir(),'vss-editorial-')))
try {
  await runStudio(async ({page,request,open,commands,schema})=>{
    const inspectDatabase=reader(folder)
    const [{id:projectId}]=(await request('list_projects',{})).value
    const call=async(cmd,args={})=>{
      const res=await request(cmd,{projectId,...args})
      assert.equal(res.error,undefined,cmd+' '+res.error)
      return res.value
    }
    const [{id:workId,documentId}]=(await call('refresh_project')).works
    const read=async()=>{
      const stored=await call('refresh_project')
      assert.deepEqual(stored.drafts,[])
      return stored.works.find(w=>w.documentId===documentId && w.id===workId)
    }
    let marker,latest,updated
    const beforeClose=[]
    await page.setViewportSize({width:1280,height:800})
    const {expected:items,disk}=await runEditorialJourney({
      page,inspectDatabase,reopen:open,
      async editAndClose(text) {
        await page.keyboard.insertText(text)
        const state=await page.evaluate(()=>{
          const current=document.querySelector('.save-state')?.className
          window.synthetic.close()
          return current
        })
        await page.waitForFunction(()=>window.synthetic.closed)
        assert.match(state,/\b(dirty|saving)\b/)
        beforeClose.push(state)
      },
      async snap(name) {
        if (!out) return
        await page.mouse.move(4,4)
        await page.evaluate(()=>document.fonts.ready)
        await page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done))))
        await page.screenshot({path:join(out,name+'.png'),animations:'disabled'})
      },
      // Cross-check both read interfaces against the disk, including after
      // the window closed and before the next UI could repair anything.
      async onCheck(stage,state,expected,annotation) {
        const work=await read()
        assert.equal(work.title,'远山')
        assert.equal(work.revision,state.documentRevision)
        assert.deepEqual(work.chapters.map(({id,title,text})=>({id,title,text})),expected)
        const entries=await call('list_annotations',{workId,documentId,expectedRevision:work.revision})
        assert.equal(entries.length,state.notes)
        if (annotation) {
          const [row]=entries
          assert.equal(row.id,state.noteId)
          for (const [key,value] of Object.entries(annotation)) assert.equal(row[key],value,key)
          if (stage==='reanchored') updated=row
          if (updated) assert.deepEqual(row,updated)
        }
        if (stage==='setup') marker=commands.length
        if (stage==='reopened') latest=work
      },
    })
    const send=page.getByRole('dialog',{name:'导出作品',exact:true})
    await send.getByRole('button',{name:'关闭',exact:true}).click()
    await send.waitFor({state:'hidden'})
    assert.deepEqual(await read(),latest)
    const active=commands.slice(marker)
    const counts=Object.fromEntries([...new Set(active)].map(cmd=>[cmd,active.filter(c=>c===cmd).length]))
    assert.equal(counts.change_annotation,2)
    assert.equal(counts.save_document,3)
    assert.ok(!counts.write_export&&!counts.choose_export_directory)
    assert.equal(await page.evaluate(note=>JSON.stringify(localStorage).includes(note),note),false)
    const evidence={schema,client:process.env.VSS_STUDIO_DIST==='1'?'dist':'source',reopens:2,changes:3,
      annotations:disk.preview.notes,status:updated.status,beforeClose,counts,chapters,expected:items.map(item=>item.text),
      note,closing,repeat,versions:[disk.open.noteVersion,disk.resolved.noteVersion,disk.reanchored.noteVersion],
      reviewOrder:[1,3,2],sourceUnchangedAfterPreview:true,diskChecks:Object.keys(disk),
      revisions:Object.values(disk).map(d=>d.documentRevision),bodySha256:disk.preview.bodySha256}
    if (out) await writeFile(join(out,'trial.json'), JSON.stringify(evidence,null,2)+'\n',{flag:'wx'})
    console.log('PASS three UI chapters, three saved edits, one resolved mark, two reopens, nine independent disk checks and ordered 1/3/2 preview')
  },{timeoutMs:26000,serviceTemp:folder})
} finally {
  // Rust cleans up its own project. Do not delete unexpected files.
  if (!readdirSync(folder).length) rmdirSync(folder)
}
