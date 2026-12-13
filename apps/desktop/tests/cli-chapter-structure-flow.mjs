import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { exchangeCli } from './cli-desktop-process.mjs'

export async function run(ctx) {
  const left='临海章\n'
  const right='🎬灯塔'
  const original=left+right
  await ctx.launch()
  await ctx.createProject()
  await ctx.draft().fill(original)
  await ctx.closeWindow()

  const fixture=JSON.parse(await ctx.inspectDatabase([
    'import json,pathlib,sqlite3,sys',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True)",
    'row=db.execute("SELECT w.project_id,w.id,d.id,d.revision,i.id FROM works w JOIN documents d ON d.work_id=w.id JOIN document_items i ON i.document_id=d.id").fetchone()',
    'print(json.dumps(dict(zip(("projectId","workId","documentId","expectedRevision","chapterId"),row))))',
  ]))
  await ctx.launch()
  const call=async(command, prompt, code=0)=>{
    const result=await exchangeCli(ctx,command,[prompt],{excluded:[right,'临海章']})
    assert.equal(result.code,code)
    return result.body
  }
  const scope={projectId:fixture.projectId,workId:fixture.workId,docId:fixture.documentId}
  const preview=async(action,chapterId,expectedRevision)=>{
    const draft={...fixture,chapterId,expectedRevision,action,commandId:randomUUID()}
    const reply=await call({type:'previewChapterStructure',draft},{...scope,text:'生成章节结构预览'})
    assert.equal(reply.ok,true)
    assert.equal(reply.result.draft.chapterId,chapterId)
    return reply.result
  }
  const confirm=(plan,choice='approve')=>({...scope,choice,fingerprint:plan.fingerprint,text:'允许本次提交章节结构修改'})
  const recover=plan=>call({type:'recoverChapterStructure',plan},{
    ...scope,fingerprint:plan.fingerprint,text:'允许本次核对章节结构操作的封存收据',
  })
  const apply=async plan=>{
    const reply=await call({type:'applyChapterStructure',plan},confirm(plan))
    assert.equal(reply.result.outcome,'committed')
    return reply.result.receipt
  }
  const hash=text=>createHash('sha256').update(text).digest('hex')

  const split=await preview({kind:'split',title:'灯塔段',offset:left.length},fixture.chapterId,fixture.expectedRevision)
  assert.equal(split.evidence.result.left.sha256,hash(left))
  assert.equal(split.evidence.result.right.sha256,hash(right))
  assert.deepEqual(await call({type:'applyChapterStructure',plan:split},confirm(split,'cancel'),3),
    {ok:false,code:'COMMAND_PERMISSION_DENIED'})
  assert.equal((await recover(split)).result.outcome,'notCommitted')
  const sealedSplit=await apply(split)
  const first=JSON.parse(sealedSplit.resultJson)
  const created=JSON.parse((await apply(await preview({kind:'create',title:'留白'},fixture.chapterId,first.revision))).resultJson)
  const moved=JSON.parse((await apply(await preview({kind:'move',index:2},created.selected_id,created.revision))).resultJson)

  const merge=await preview({kind:'merge',previousChapterId:fixture.chapterId},first.selected_id,moved.revision)
  assert.equal(merge.evidence.result.merged.sha256,hash(original))
  const sealedMerge=await apply(merge)
  assert.equal(JSON.parse(sealedMerge.resultJson).selected_id,fixture.chapterId)
  const replay=await recover(merge)
  assert.equal(replay.result.outcome,'replayed')
  assert.deepEqual(replay.result.receipt,sealedMerge)
  assert.deepEqual((await recover(split)).result.receipt,sealedSplit)

  const state=JSON.parse(await ctx.inspectDatabase([
    'import json,pathlib,sqlite3,sys',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True)",
    'rows=db.execute("""SELECT i.id, json_extract(s.metadata_json,\'$.archived\'), b.content_json',
    'FROM document_items i JOIN document_sections s ON s.id=i.section_id JOIN content_blocks b ON b.id=i.standalone_content_block_id ORDER BY s.sort_order""").fetchall()',
    'operations=db.execute("""SELECT e.operation_type FROM edit_operations e JOIN command_receipts r ON r.operation_id=e.id',
    'WHERE json_extract(r.result_json,\'$.cli.origin\')=\'desktop_cli\' ORDER BY json_extract(r.result_json,\'$.revision\')""").fetchall()',
    'assert not db.execute("PRAGMA foreign_key_check").fetchall()',
    'print(json.dumps(dict(placements=[[i,archived,json.loads(body)["text"]] for i,archived,body in rows],operations=[row[0] for row in operations])))',
  ]))
  assert.deepEqual(state.placements,[
    [fixture.chapterId,0,original],
    [first.selected_id,1,right],
    [created.selected_id,0,''],
  ])
  assert.deepEqual(state.operations,['chapter.split','chapter.create','chapter.move','chapter.merge'])
  await ctx.openProject()
  await ctx.page.waitForFunction(value=>document.querySelector('textarea.prose')?.value===value,original)
  await ctx.pass('The native CLI previewed, cancelled and committed exact chapter operations; reopen preserved text and archived identities')
  await ctx.closeWindow()
}
