// Independent oracle for the one-work editorial exercise. The caller owns the
// isolated file and its identity checks. Neither command lines nor evidence
// contain chapter text, titles, quotations or annotation bodies.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { desktopSchema, verifyApplied } from './development-lineage.mjs'

const digest = value => createHash('sha256').update(JSON.stringify(value), 'utf8').digest('hex')

const inspection = String.raw`
import hashlib,json,pathlib,sqlite3,sys,uuid

def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(',',':'))
def sha(text):
    return hashlib.sha256(text.encode('utf-8')).hexdigest()
def digest(value):
    return sha(canonical(value))
def require(condition):
    if not condition:
        raise ValueError()

db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro', uri=True, timeout=5)
db.row_factory=sqlite3.Row
def rows(sql, params=()):
    return db.execute(sql,params).fetchall()
def scalar(sql, params=()):
    return db.execute(sql,params).fetchone()[0]

stage='database'
try:
    db.execute('PRAGMA query_only=ON')
    db.execute('BEGIN')
    require(scalar('PRAGMA application_id') == 0x56535344)
    version=scalar('PRAGMA user_version')
    integrity=[r[0] for r in rows('PRAGMA integrity_check')]
    violations=len(rows('PRAGMA foreign_key_check'))
    require(integrity == ['ok'] and violations == 0)
    migrations=[list(r) for r in rows("""SELECT version,migration_name,checksum FROM schema_migrations
        WHERE execution_state='applied' ORDER BY version""")]
    require(len(migrations) == scalar('SELECT count(*) FROM schema_migrations'))

    stage='project and document'
    (subject,)=rows("""SELECT p.id,w.name,d.id,d.revision FROM projects p
        JOIN works w ON w.project_id=p.id JOIN documents d ON d.work_id=w.id
        WHERE p.deleted_at IS NULL AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.deleted_at IS NULL
          AND d.document_type IN ('notes','novel') AND d.editor_type='novel'
          AND d.format='prose' AND d.assembly_mode='custom'""")
    project,title,doc,revision=subject
    require(scalar('SELECT count(*) FROM projects') == scalar('SELECT count(*) FROM works') ==
            scalar('SELECT count(*) FROM documents') == 1)
    require([tuple(r) for r in rows('SELECT DISTINCT project_id,environment_id FROM command_receipts')]
            == [(project,'development')])
    stage='pending checkpoints'
    pending=scalar("SELECT count(*) FROM save_checkpoints WHERE status='available'")
    require(pending == 0)

    stage='chapter placements'
    ordered=[]
    blocks={}
    for pos,row in enumerate(rows("""SELECT i.id,s.title,s.sort_order,s.metadata_json,b.id,b.revision,b.content_json
        FROM document_items i
        JOIN document_sections s ON s.id=i.section_id AND s.document_id=i.document_id
        JOIN content_blocks b ON b.id=i.standalone_content_block_id AND b.owner_document_id=i.document_id
        WHERE i.document_id=? AND i.item_type='standalone_content' AND i.sort_order=0
          AND s.parent_section_id IS NULL AND b.origin_document_id=i.document_id
          AND b.deleted_at IS NULL AND b.block_type='vss.plain_text.v1'
        ORDER BY s.sort_order""",(doc,))):
        item,name,order,metadata,block,block_version,content=row
        require(order == pos and 1 <= block_version <= revision)
        require(canonical(json.loads(metadata)) == canonical({'vssChapter':1,'archived':False}))
        body=json.loads(content)
        require(list(body) == ['text'] and isinstance(body['text'],str))
        blocks[item]=(block,block_version,body['text'])
        ordered.append([item,name,body['text']])
    require(len(ordered) == len(blocks) == len(set(b[0] for b in blocks.values())) > 0)
    require(len(ordered) == scalar('SELECT count(*) FROM document_items') ==
            scalar('SELECT count(*) FROM document_sections') ==
            scalar('SELECT count(*) FROM content_blocks WHERE deleted_at IS NULL'))

    stage='annotation identity'
    notes=scalar('SELECT count(*) FROM comments')
    require(notes in (0,1) and notes == scalar('SELECT count(*) FROM content_anchors'))
    note_id=note_version=anchor_id=anchor_version=note_hash=None
    if notes:
        (row,)=rows("""SELECT c.id,c.revision,c.status,c.body,a.id,a.revision,a.document_item_id,
            a.content_block_id,a.anchor_data_json,a.context_snapshot,a.fingerprint_sha256
            FROM comments c JOIN content_anchors a ON a.comment_id=c.id AND a.document_id=c.target_entity_id
            WHERE c.project_id=? AND c.target_entity_type='document' AND c.target_entity_id=?
              AND c.comment_type='revision_request' AND c.source='user'
              AND a.anchor_type='text_range' AND a.status='attached'""",(project,doc))
        note_id,note_version,status,body,anchor_id,anchor_version,item,block,data,context,fingerprint=row
        require(str(uuid.UUID(note_id)) == note_id and str(uuid.UUID(anchor_id)) == anchor_id)
        require((status,note_version,anchor_version) in [('open',1,1),('resolved',2,1),('resolved',3,2)])
        stage='anchor and current text'
        owner,block_version,raw=blocks[item]
        require(block == owner)
        anchor=json.loads(data)
        start,quote=anchor['start'],anchor['quote']
        text=raw.replace('\r\n','\n').replace('\r','\n')
        require(type(start) is int and 0 <= start <= 2*len(text) and quote)
        # UTF-16 coordinates refer to the LF editor view. The fingerprint
        # also covers the original, unnormalised block bytes and revision.
        left=text.encode('utf-16-le')[:2*start].decode('utf-16-le')
        require(text.startswith(quote,len(left)))
        end=len(left)+len(quote)
        expected={'schema':1,'start':start,'quote':quote,'prefix':left[-48:],'suffix':text[end:end+48],
                  'block_revision':block_version,'body_sha256':sha(raw)}
        require(canonical(anchor) == canonical(expected))
        require(context == expected['prefix']+quote+expected['suffix'])
        require(fingerprint == digest({'chapter':item,'block':block,'anchor':expected}))
        note_hash=digest([item,quote,body,status,note_version,start])

    print(json.dumps(dict(schema=version,integrity=integrity[0],foreignKeys=violations,migrations=migrations,
        workDigest=digest(title),documentRevision=revision,chapters=len(ordered),chapterDigest=digest(ordered),
        bodySha256=digest([r[2] for r in ordered]),notes=notes,noteDigest=note_hash,noteId=note_id,
        noteVersion=note_version,anchorId=anchor_id,anchorVersion=anchor_version,pendingDrafts=pending)))
except Exception:
    sys.exit('Editorial disk check failed at '+stage)
finally:
    db.close()
`.trim().split('\n')

export async function verifyEditorialDisk(inspectDatabase, chapters, expectedNote) {
  const { migrations, workDigest, chapterDigest, noteDigest, ...evidence } = JSON.parse(await inspectDatabase(inspection))
  assert.equal(evidence.schema, desktopSchema, 'Editorial database schema')
  verifyApplied(migrations)
  assert.equal(workDigest, digest('远山'), 'Unexpected exercise work')
  assert.equal(evidence.chapters, chapters.length, 'Unexpected chapter count')
  assert.equal(chapterDigest, digest(chapters.map(c => [c.id, c.title, c.text])), 'Chapter identity, order, title or text changed')
  assert.equal(evidence.bodySha256, digest(chapters.map(c => c.text)), 'Chapter body digest')
  assert.equal(evidence.notes, expectedNote === null ? 0 : 1, 'Unexpected annotation count')
  if (expectedNote !== null) {
    const { chapterId, quote, body, status, version, start } = expectedNote
    assert.equal(noteDigest, digest([chapterId, quote, body, status, version, start]), 'Annotation or anchor changed')
  }
  return evidence
}
