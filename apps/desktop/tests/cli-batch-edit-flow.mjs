import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { lstat, readFile, realpath, rename, rm, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { exchangeCli } from './cli-desktop-process.mjs'

// Run through writing-smoke in an isolated Windows Development exercise.
export async function run(ctx) {
  const original=['第一稿旧灯下雨\n第一稿保留后段','第二稿旧灯独立\n第二稿保留后段']
  const written=['第一稿新灯下雨\n第一稿保留后段','第二稿远灯独立\n第二稿保留后段']
  await ctx.launch()
  await ctx.createProject()
  await ctx.draft().fill(original[0])
  await ctx.closeWindow()

  const [siblingId,chapterId,blockId]=Array.from({length:3},()=>randomUUID())
  const fixture=JSON.parse(await ctx.inspectDatabase([
    'import json,pathlib,sqlite3,sys',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=rw',uri=True)",
    'db.execute("PRAGMA foreign_keys=ON")',
    'db.execute("PRAGMA recursive_triggers=ON")',
    'db.execute("BEGIN IMMEDIATE")',
    'row=db.execute("""SELECT w.project_id,w.id,d.id,d.revision,i.id FROM works w',
    'JOIN documents d ON d.work_id=w.id JOIN document_items i ON i.document_id=d.id""").fetchone()',
    'p,w,d,r,i=row',
    `other,chapter,block,body=json.loads(${JSON.stringify(JSON.stringify([siblingId,chapterId,blockId,original[1]]))})`,
    'db.execute("INSERT INTO documents(id,work_id,title,document_type,created_at,updated_at) VALUES(?,?,\'对照文稿\',\'novel\',1,1)",(other,w))',
    'db.execute("INSERT INTO content_blocks(id,origin_document_id,owner_document_id,block_type,content_json,created_at,updated_at) VALUES(?,?,?,\'vss.plain_text.v1\',?,1,1)",(block,other,other,json.dumps(dict(text=body))))',
    'db.execute("INSERT INTO document_items(id,document_id,item_type,standalone_content_block_id,created_at,updated_at) VALUES(?,?,\'standalone_content\',?,1,1)",(chapter,other,block))',
    'assert not db.execute("PRAGMA foreign_key_check").fetchall()',
    'db.commit()',
    'print(json.dumps(dict(project=p,work=w,documents=[d,other],revisions=[r,1],chapters=[i,chapter])))',
  ]))

  const expect=async(command, prompts, code=0)=>{
    const result=await exchangeCli(ctx,command,prompts,{excluded:original})
    assert.equal(result.code,code)
    return result.body
  }
  const currentText=async()=>JSON.parse(await ctx.inspectDatabase([
    'import json,pathlib,sqlite3,sys',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True)",
    'rows=db.execute("""SELECT d.title,d.revision,b.content_json FROM documents d JOIN document_items i ON i.document_id=d.id JOIN content_blocks b ON b.id=i.standalone_content_block_id ORDER BY CASE d.title WHEN \'正文\' THEN 0 ELSE 1 END""").fetchall()',
    'groups=db.execute("""SELECT count(*),count(DISTINCT o.transaction_id),count(DISTINCT o.operation_group_id) FROM edit_operations o',
    'JOIN command_receipts c ON c.operation_id=o.id WHERE json_extract(c.result_json,\'$.batch.origin\')=\'desktop_cli\'""").fetchone()',
    'assert not db.execute("PRAGMA foreign_key_check").fetchall()',
    'print(json.dumps(dict(texts=[json.loads(row[2])["text"] for row in rows],revisions=[row[1] for row in rows],groups=groups)))',
  ]))
  await ctx.launch()
  const draft={
    projectId:fixture.project,batchId:randomUUID(),
    items:fixture.documents.map((documentId,index)=>({
      documentId,chapterId:fixture.chapters[index],expectedRevision:fixture.revisions[index],commandId:randomUUID(),
      find:'旧灯',replace:index?'远灯':'新灯',
    })),
  }
  const closeProject=async()=>{
    await ctx.button('文件').click()
    await ctx.page.getByRole('menuitem',{name:'关闭项目',exact:true}).click()
    await ctx.page.getByRole('button',{name:/^新建项目/}).first().waitFor()
  }
  // Start with the editor holding the exact project, then release it while the library stays visible.
  await ctx.openProject()
  assert.deepEqual(await expect({type:'batchPreview',draft},[],4),{ok:false,code:'PROJECT_BUSY'})
  await closeProject()
  const preview=await expect({type:'batchPreview',draft},[{projectId:fixture.project,text:'生成章节批量替换预览'}])
  assert.equal(preview.ok,true)
  assert.deepEqual(preview.result.snapshots.map(item=>item.workId),[fixture.work,fixture.work])
  assert.notEqual(preview.result.snapshots[0].blockId,preview.result.snapshots[1].blockId)
  for(let i=0;i<2;i++) {
    const difference=preview.result.snapshots[i].difference
    assert.equal(difference.before,original[i].split('\n')[0])
    assert.equal(difference.after,written[i].split('\n')[0])
    assert.equal(difference.originalLineEnding,'lf')
  }
  assert.match(preview.result.fingerprint,/^[0-9a-f]{64}$/u)
  const selection={plan:preview.result,selectedCommandIds:draft.items.map(item=>item.commandId)}
  const apply={type:'batchApply',selection}
  const recover={type:'batchRecover',selection}
  const review=(index,choice='approve',plan=selection.plan)=>({
    projectId:fixture.project,workId:fixture.work,docId:fixture.documents[index],choice,
    text:(index===0?'文档：正文':'文档：对照文稿'),fingerprint:plan.fingerprint,
  })
  const recall={projectId:fixture.project,text:'允许读取这批已选章节改写的封存收据',fingerprint:selection.plan.fingerprint}
  const exercise=ctx.evidence.exercise
  assert.match(exercise,/^[0-9a-f-]{36}$/u)
  const bindings=join(process.env.LOCALAPPDATA,'com.visualstorystudio.desktop.development','writer-v1','exercises',exercise,'bindings')
  const record=join(bindings,fixture.project+'.dev-project.json')
  const file=await lstat(record)
  assert.ok(file.isFile()&&!file.isSymbolicLink())
  const registration=await readFile(record)
  const grant=JSON.parse(registration)
  assert.equal(grant.id,fixture.project)
  assert.equal(await realpath(grant.path),await realpath(ctx.location))
  const retired=join(bindings,'retired-'+randomUUID())
  let movedGrant=false,newGrant=false
  try {
    const replaceAfterPrompt=async()=>{
      await rename(record,retired)
      movedGrant=true
      await writeFile(record,registration,{flag:'wx'})
      newGrant=true
    }
    assert.deepEqual(await expect(apply,[review(0),{...review(1),beforeChoice:replaceAfterPrompt}],3),
      {ok:false,code:'COMMAND_PERMISSION_DENIED'})
  } finally {
    if(newGrant) await rm(record)
    if(movedGrant) await rename(retired,record)
  }
  assert.deepEqual(await currentText(),{texts:original,revisions:fixture.revisions,groups:[0,0,0]})
  assert.deepEqual(await expect(apply,[review(0),review(1,'cancel')],3),{ok:false,code:'COMMAND_PERMISSION_DENIED'})
  assert.deepEqual(await currentText(),{texts:original,revisions:fixture.revisions,groups:[0,0,0]})
  assert.equal((await expect(recover,[recall])).result.outcome,'notCommitted')
  const committed=await expect(apply,[review(0),review(1)])
  assert.equal(committed.result.outcome,'committed')
  assert.deepEqual(await currentText(),{texts:written,revisions:fixture.revisions.map(revision=>revision+1),groups:[2,1,2]})
  const recovered=await expect(recover,[recall])
  assert.equal(recovered.result.outcome,'replayed')
  assert.deepEqual(recovered.result.receipts.map(row=>row.resultJson),committed.result.receipts.map(row=>row.resultJson))
  const replayed=await expect(apply,[recall])
  assert.equal(replayed.result.outcome,'replayed')
  assert.deepEqual(await currentText(),{texts:written,revisions:fixture.revisions.map(revision=>revision+1),groups:[2,1,2]})

  const staleDraft={...draft,batchId:randomUUID(),items:draft.items.map(item=>({
    ...item,commandId:randomUUID(),expectedRevision:item.expectedRevision+1,find:item.replace,replace:'岸灯',
  }))}
  const stalePreview=await expect({type:'batchPreview',draft:staleDraft},[{projectId:fixture.project,text:'生成章节批量替换预览'}])
  await ctx.openProject()
  const selector=ctx.page.getByLabel('当前作品',{exact:true})
  for(let index=0;index<2;index++){
    await selector.selectOption(fixture.documents[index])
    await ctx.page.waitForFunction(
      text=>document.querySelector('textarea.prose')?.value===text,
      written[index],
    )
  }
  await selector.selectOption(fixture.documents[0])
  await ctx.page.waitForFunction(text=>document.querySelector('textarea.prose')?.value===text,written[0])
  const edited=written[0]+'。'
  await ctx.draft().fill(edited)
  await closeProject()
  const staleApply={type:'batchApply',selection:{plan:stalePreview.result,
    selectedCommandIds:staleDraft.items.map(item=>item.commandId)}}
  assert.deepEqual(await expect(staleApply,[],5),{ok:false,code:'REVISION_CONFLICT',failedItem:{
    index:0,commandId:staleDraft.items[0].commandId,documentId:fixture.documents[0],chapterId:fixture.chapters[0],
  }})
  assert.deepEqual(await currentText(),{texts:[edited,written[1]],
    revisions:[fixture.revisions[0]+2,fixture.revisions[1]+1],groups:[2,1,2]})
  await ctx.pass('Native CLI cancelled and atomically edited two reopened prose documents of one Work, recovered sealed receipts, and rejected a stale plan')

  const permit={projectId:fixture.project,text:'核对 Codex 批次'}
  const verify=selection=>({type:'batchReview',selection})
  const stale=(await expect(verify(selection),[permit])).result
  assert.equal(stale.canRevert,false)
  assert.equal(stale.reviewFingerprint,null)
  assert.deepEqual(stale.items.map(row=>row.status),['contentChanged','ready'])

  // Start a fresh pair on the actual edited document, then roll it back as
  // another atomic group. This must retain the desktop author's last edit.
  const reversibleDraft={...staleDraft,batchId:randomUUID(),items:staleDraft.items.map((item,index)=>({
    ...item,commandId:randomUUID(),expectedRevision:item.expectedRevision+(index===0?1:0),
    replace:index?'':'灯',
  }))}
  const nextPreview=await expect({type:'batchPreview',draft:reversibleDraft},[{projectId:fixture.project,text:'生成章节批量替换预览'}])
  const restoreSelection={plan:nextPreview.result,selectedCommandIds:reversibleDraft.items.map(item=>item.commandId)}
  const applied=await expect({type:'batchApply',selection:restoreSelection},[0,1].map(i=>review(i,'approve',restoreSelection.plan)))
  assert.equal(applied.result.outcome,'committed')
  const changed=await currentText()
  assert.deepEqual(changed.texts,[edited.replace('新灯','灯'),written[1].replace('远灯','')])
  assert.deepEqual(changed.groups,[4,2,4])
  assert.deepEqual(await expect(verify(restoreSelection),[{...permit,choice:'cancel'}],3),{ok:false,code:'COMMAND_PERMISSION_DENIED'})
  const checked=(await expect(verify(restoreSelection),[permit])).result
  assert.equal(checked.canRevert,true)
  assert.deepEqual(checked.items.map(item=>item.status),['ready','ready'])
  assert.match(checked.reviewFingerprint,/^[0-9a-f]{64}$/u)
  const request={selection:restoreSelection,reviewFingerprint:checked.reviewFingerprint,
    batchId:randomUUID(),commandIds:checked.items.map(()=>randomUUID())}
  const revert={type:'batchRevert',request}
  const recoverRevert={type:'batchRecoverRevert',request}
  const reverse=(i,choice)=>({...review(i,choice),fingerprint:request.reviewFingerprint})
  const readOnly={projectId:fixture.project,text:'仅允许回读这次撤销的封存收据',fingerprint:request.reviewFingerprint}
  assert.deepEqual(await expect(revert,[reverse(0),reverse(1,'cancel')],3),{ok:false,code:'COMMAND_PERMISSION_DENIED'})
  assert.deepEqual(await currentText(),changed)
  assert.equal((await expect(recoverRevert,[readOnly])).result.outcome,'notCommitted')
  const restored=(await expect(revert,[reverse(0),reverse(1)])).result
  assert.equal(restored.outcome,'committed')
  assert.deepEqual(await currentText(),{texts:[edited,written[1]],revisions:changed.revisions.map(r=>r+1),groups:[6,3,6]})
  for(const call of [recoverRevert,revert]){
    const replay=(await expect(call,[readOnly])).result
    assert.equal(replay.outcome,'replayed')
    assert.deepEqual(replay.receipts.map(r=>r.resultJson),restored.receipts.map(r=>r.resultJson))
  }
  await ctx.openProject()
  for(let index=0;index<2;index++){
    await selector.selectOption(fixture.documents[index])
    await ctx.page.waitForFunction(text=>document.querySelector('textarea.prose')?.value===text,index?written[1]:edited)
  }
  await closeProject()
  assert.deepEqual((await currentText()).groups,[6,3,6])
  await ctx.pass('Native CLI reviewed and reversed a second batch, retaining the latest authored draft, both document histories and one reversal transaction')
  await ctx.closeWindow()
}
