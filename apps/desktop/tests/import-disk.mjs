import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
import {desktopSchema, verifyApplied} from './development-lineage.mjs'

const digest = text => createHash('sha256').update(text,'utf8').digest('hex')

// This inspector runs against only the disposable test database. It never
// receives expected titles, IDs or chapter text. Only digests leave Python.
const query = String.raw`
import hashlib,json,pathlib,sqlite3,sys
def sha(text):
    return hashlib.sha256(text.encode('utf-8')).hexdigest()
db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True,timeout=5)
db.execute('PRAGMA query_only=ON')
db.execute('BEGIN')
def rows(sql,params=()):
    return db.execute(sql,params).fetchall()
def scalar(sql):
    return rows(sql)[0][0]
assert scalar('PRAGMA application_id')==0x56535344
assert rows('PRAGMA integrity_check')==[('ok',)]
assert not rows('PRAGMA foreign_key_check')
assert scalar("SELECT count(*) FROM save_checkpoints WHERE status='available'")==0
assert scalar("SELECT count(*) FROM edit_operations WHERE operation_type='work.import'")==1
assert scalar("SELECT count(*) FROM command_receipts WHERE command_type='work.import'")==1
(result,operation,work,document,revision,title,command),=rows("""
    SELECT r.result_json,o.operation_data_json,w.id,d.id,d.revision,w.name,r.command_id
    FROM command_receipts r
    JOIN edit_operations o ON r.operation_id=o.id AND r.command_id=o.command_id
      AND r.session_id=o.session_id AND r.transaction_id=o.transaction_id
      AND r.operation_group_id=o.operation_group_id AND r.project_id=o.project_id
      AND r.environment_id=o.environment_id AND o.operation_type=r.command_type
    JOIN edit_sessions e ON e.id=o.session_id AND e.project_id=o.project_id
    JOIN works w ON w.id=o.target_id AND w.project_id=o.project_id
    JOIN documents d ON d.work_id=w.id AND d.id=e.document_id
    WHERE r.command_type='work.import' AND r.environment_id='development'
      AND o.target_type='work' AND o.sequence_no=1 AND e.status='closed'
      AND e.editor_type='novel' AND w.deleted_at IS NULL AND w.archived_at IS NULL
      AND d.deleted_at IS NULL AND d.editor_type='novel' AND d.format='prose'""")
assert json.loads(result)=={'work_id':work,'document_id':document}
data=json.loads(operation)
assert set(data)=={'document_id','initial_blocks'} and data['document_id']==document
ordered=[]
for i,row in enumerate(rows("""
    SELECT i.id,s.title,s.sort_order,s.metadata_json,b.id,b.content_json
    FROM document_items i
    JOIN document_sections s ON s.id=i.section_id AND s.document_id=i.document_id
    JOIN content_blocks b ON b.id=i.standalone_content_block_id AND b.owner_document_id=i.document_id
    WHERE i.document_id=? AND i.item_type='standalone_content' AND i.sort_order=0
      AND s.parent_section_id IS NULL AND b.origin_document_id=i.document_id
      AND b.deleted_at IS NULL AND b.block_type='vss.plain_text.v1'
    ORDER BY s.sort_order""",(document,))):
    item,name,order,meta,block,content=row
    assert order==i and json.loads(meta)=={'vssChapter':1,'archived':False}
    assert item in data['initial_blocks']
    if revision==1: assert data['initial_blocks'][item]==block
    body=json.loads(content)
    assert list(body)==['text']
    ordered.append([sha(item),sha(name),sha(body['text'])])
assert len(set(data['initial_blocks'].values()))==len(ordered)==len(data['initial_blocks'])
assert len(ordered)==rows('SELECT count(*) FROM document_items WHERE document_id=?',(document,))[0][0]
assert len(ordered)==rows('SELECT count(*) FROM document_sections WHERE document_id=?',(document,))[0][0]
migrations=rows("SELECT version,migration_name,checksum FROM schema_migrations WHERE execution_state='applied' ORDER BY version")
assert len(migrations)==scalar('SELECT count(*) FROM schema_migrations')
print(json.dumps(dict(schema=scalar('PRAGMA user_version'),migrations=migrations,revision=revision,
    works=scalar('SELECT count(*) FROM works'),command=sha(command),title=sha(title),ordered=ordered,
    work=sha(work),document=sha(document))))
db.close()
`

// Compare the independently resolved placements to the application response.
// The caller also compares that response with the original synthetic text.
export function verifyImportDisk(read,work,command) {
  const result=JSON.parse(read(query.split('\n')))
  verifyApplied(result.migrations)
  assert.equal(result.schema,desktopSchema)
  assert.equal(result.works,2)
  assert.equal(result.command,digest(command))
  assert.equal(result.work,digest(work.id))
  assert.equal(result.document,digest(work.documentId))
  assert.equal(result.title,digest(work.title))
  assert.equal(result.revision,work.revision)
  assert.deepEqual(result.ordered,work.chapters.map(c=>[digest(c.id),digest(c.title),digest(c.text)]))
  return {revision:result.revision,bodySha256:result.ordered.map(row=>row[2])}
}
