import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { readFile } from 'node:fs/promises'
import { exchangeCli } from './cli-desktop-process.mjs'

// Run through writing-smoke against the real Windows binary and a fresh exercise.
export async function run(ctx) {
  const [nodeId, template, level, event, link, reveal] = Array.from({length:6},()=>randomUUID())
  const secret='synthetic body intentionally excluded from CLI output'
  await ctx.launch()
  await ctx.createProject()
  await ctx.draft().fill(secret)
  const scope = JSON.parse(await ctx.inspectDatabase([
    'import json,pathlib,sqlite3,sys',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True)",
    'result=db.execute("SELECT w.project_id,w.id,d.id FROM works w JOIN documents d ON d.work_id=w.id").fetchone()',
    'print(json.dumps(dict(zip(("projectId","workId","documentId"),result))))',
  ]))

  const exchange=(command,choice)=>exchangeCli(ctx,command,choice?[{
    projectId:command.projectId,workId:command.workId,nodeId:command.nodeId,choice,
  }]:[],{excluded:[secret]})

  const inspect={type:'inspectStoryNode',...scope,nodeId}
  assert.deepEqual(await exchange(inspect),{code:4,body:{ok:false,code:'PROJECT_BUSY'}})
  await ctx.closeWindow()
  await ctx.inspectDatabase([
    'import json,pathlib,sqlite3,sys',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=rw',uri=True)",
    'db.execute("PRAGMA foreign_keys=ON")',
    'db.execute("PRAGMA recursive_triggers=ON")',
    'db.execute("BEGIN IMMEDIATE")',
    `p,w,n,t,l,e,link,r=json.loads(${JSON.stringify(JSON.stringify([scope.projectId,scope.workId,nodeId,template,level,event,link,reveal]))})`,
    'db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?,?,\'模板\',1,1)",(t,p))',
    'db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at) VALUES(?,?,1,\'场\',\'terminal\',0,1,1)",(l,t))',
    'db.execute("UPDATE works SET structure_template_id=? WHERE id=?",(t,w))',
    'db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at) VALUES(?,?,?,?,\'灯塔\',1,1)",(n,w,t,l))',
    'db.execute("INSERT INTO story_events(id,project_id,title,event_category,created_at,updated_at) VALUES(?,?,\'亮灯\',\'signal\',1,1)",(e,p))',
    'db.execute("INSERT INTO event_work_links(id,project_id,event_id,work_id,usage_role,created_at,updated_at) VALUES(?,?,?,?,\'primary\',1,1)",(link,p,e,w))',
    'db.execute("INSERT INTO event_presentations(id,project_id,event_work_link_id,event_id,work_id,node_id,presentation_type,reveal_order,created_at,updated_at) VALUES(?,?,?,?,?,?,\'direct\',4,1,1)",(r,p,link,e,w,n))',
    'assert not db.execute("PRAGMA foreign_key_check").fetchall()',
    'db.commit()',
    'print("ready")',
  ])
  const digest = async () => createHash('sha256').update(await readFile(ctx.database)).digest('hex')
  const before=await digest()
  await ctx.launch() // Keep a visible desktop without holding the synthetic project's writer lock.
  assert.deepEqual(await exchange(inspect,'cancel'),{code:3,body:{ok:false,code:'COMMAND_PERMISSION_DENIED'}})
  const list=await exchange({type:'listStoryNodes',projectId:scope.projectId,workId:scope.workId},'approve')
  assert.equal(list.code,0)
  assert.deepEqual(list.body.result.nodes.map(node=>node.id),[nodeId])
  const approved=await exchange(inspect,'approve')
  assert.equal(approved.code,0)
  const result=approved.body.result
  assert.equal(result.node.id,nodeId)
  assert.equal(result.document.id,scope.documentId)
  assert.equal(result.collections.presentations.items[0].eventId,event)
  assert.equal(result.collections.presentations.items[0].revealOrder,4)
  assert.match(result.fingerprint,/^[a-f0-9]{64}$/u)
  assert.deepEqual(await exchange({...inspect,nodeId:randomUUID()},'approve'),{code:4,body:{ok:false,code:'TARGET_NOT_FOUND'}})
  assert.equal(await digest(),before)
  await ctx.pass('Separate CLI process honored project lock, cancel and scoped native consent; metadata read preserved project bytes')
  await ctx.closeWindow()
}
