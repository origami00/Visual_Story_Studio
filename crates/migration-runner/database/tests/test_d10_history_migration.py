import hashlib
import pathlib
import sqlite3
import unittest
import uuid

ROOT = pathlib.Path(__file__).resolve().parents[2]
BASE_DDL = (ROOT / 'database/schema_vss_p0_baseline_retrieved_20261115.sql').read_text(encoding='utf-8')
D10_DDL = (ROOT / 'database/migrations/002_d10_history.sql').read_text(encoding='utf-8')
NOW = 1_800_000_000_000


def uid():
    return str(uuid.uuid4())


class D10HistoryMigrationTests(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(':memory:')
        self.db.execute('PRAGMA foreign_keys=ON')
        self.db.executescript(BASE_DDL)
        self.p1, self.w1, self.t1, self.l1 = uid(), uid(), uid(), uid()
        self.n1, self.v1, self.d1 = uid(), uid(), uid()
        self.db.execute(
            'INSERT INTO projects(id,name,created_at,updated_at) VALUES(?,?,?,?)',
            (self.p1, 'Project One', NOW, NOW),
        )
        self.db.execute(
            'INSERT INTO works(id,project_id,name,work_type,created_at,updated_at) VALUES(?,?,?,?,?,?)',
            (self.w1, self.p1, 'Work One', 'novel', NOW, NOW),
        )
        self.db.execute(
            'INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?,?,?,?,?)',
            (self.t1, self.p1, 'Template One', NOW, NOW),
        )
        self.db.execute(
            'INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at) VALUES(?,?,?,?,?,?)',
            (self.l1, self.t1, 0, 'Root', NOW, NOW),
        )
        self.db.execute(
            '''INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at)
               VALUES(?,?,?,?,?,?,?,?)''',
            (self.n1, self.w1, self.t1, self.l1, 'Node One', 0, NOW, NOW),
        )
        self.db.execute(
            'INSERT INTO content_variants(id,node_id,name,created_at,updated_at) VALUES(?,?,?,?,?)',
            (self.v1, self.n1, 'Variant One', NOW, NOW),
        )
        self.db.execute(
            'INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?,?,?,?,?)',
            (self.d1, self.w1, 'Document One', NOW, NOW),
        )
        self.db.commit()
        self.db.execute('''CREATE TEMP TABLE vss_migration_context(
            singleton INTEGER PRIMARY KEY CHECK(singleton=1), environment_id TEXT NOT NULL)''')
        self.db.execute("INSERT INTO temp.vss_migration_context VALUES(1,'development')")

    def tearDown(self):
        self.db.close()

    def migrate(self):
        self.db.executescript('BEGIN IMMEDIATE;\n' + D10_DDL + '\nCOMMIT;')

    def add_revision(self, subject_type='story_node', subject_id=None, project_id=None,
                     revision_number=1, parent_revision_id=None, environment='development'):
        subject_id = subject_id or self.n1
        project_id = project_id or self.p1
        snapshot = '{"node":"snapshot"}'
        digest = hashlib.sha256(snapshot.encode('utf-8')).hexdigest()
        rid = uid()
        self.db.execute('''INSERT INTO revisions(
            id,environment_id,project_id,subject_type,subject_id,revision_number,
            parent_revision_id,transaction_id,revision_kind,operation_summary,
            snapshot_scope,snapshot_schema_version,snapshot_json,snapshot_ref,
            snapshot_hash,integrity_status,source,created_at
        ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)''',
            (rid, environment, project_id, subject_type, subject_id, revision_number,
             parent_revision_id, uid(), 'manual', 'test snapshot', 'entity', 1,
             snapshot, None, digest, 'verified', 'user', NOW))
        return rid

    def add_session(self, document_id=None, variant_id=None, project_id=None,
                    environment='development', base_revision_id=None):
        sid = uid()
        self.db.execute('''INSERT INTO edit_sessions(
            id,environment_id,project_id,editor_type,document_id,variant_id,status,
            started_at,last_activity_at,closed_at,base_revision_id,lease_token,
            lease_expires_at,revision,metadata_json
        ) VALUES(?,?,?,?,?,?,'open',?,?,NULL,?,NULL,NULL,1,'{}')''',
            (sid, environment, project_id or self.p1, 'novel', document_id,
             variant_id, NOW, NOW, base_revision_id))
        return sid

    def test_01_migration_adds_d10_tables_and_clean_foreign_keys(self):
        self.migrate()
        tables = {r[0] for r in self.db.execute("SELECT name FROM sqlite_master WHERE type='table'")}
        self.assertTrue({'revision_subjects','revisions','edit_sessions','edit_operations','save_checkpoints'} <= tables)
        self.assertEqual([], self.db.execute('PRAGMA foreign_key_check').fetchall())

    def test_02_existing_core_entities_are_registered_with_project_scope(self):
        self.migrate()
        got = self.db.execute('''SELECT subject_type,subject_id,project_id,lifecycle_state
          FROM revision_subjects WHERE subject_id IN (?,?,?,?,?)''',
          (self.p1,self.w1,self.n1,self.v1,self.d1)).fetchall()
        rows = {(a,b):(c,d) for a,b,c,d in got}
        self.assertEqual((None,'active'), rows[('project',self.p1)])
        for typ, ident in [('work',self.w1),('story_node',self.n1),('content_variant',self.v1),('document',self.d1)]:
            self.assertEqual((self.p1,'active'), rows[(typ,ident)])

    def test_03_new_project_work_node_variant_document_are_registered(self):
        self.migrate()
        p2,w2,t2,l2,n2,v2,d2 = [uid() for _ in range(7)]
        self.db.execute('INSERT INTO projects(id,name,created_at,updated_at) VALUES(?,?,?,?)',(p2,'P2',NOW,NOW))
        self.db.execute('INSERT INTO works(id,project_id,name,work_type,created_at,updated_at) VALUES(?,?,?,?,?,?)',(w2,p2,'W2','novel',NOW,NOW))
        self.db.execute('INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?,?,?,?,?)',(t2,p2,'T2',NOW,NOW))
        self.db.execute('INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at) VALUES(?,?,?,?,?,?)',(l2,t2,0,'Root',NOW,NOW))
        self.db.execute('INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at) VALUES(?,?,?,?,?,?,?)',(n2,w2,t2,l2,'N2',NOW,NOW))
        self.db.execute('INSERT INTO content_variants(id,node_id,name,created_at,updated_at) VALUES(?,?,?,?,?)',(v2,n2,'V2',NOW,NOW))
        self.db.execute('INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?,?,?,?,?)',(d2,w2,'D2',NOW,NOW))
        # Only Project, Work, StoryNode, Variant and Document are registered; templates/levels are not Revision targets.
        self.assertEqual(4, self.db.execute('SELECT count(*) FROM revision_subjects WHERE project_id=?',(p2,)).fetchone()[0])

    def test_04_soft_delete_updates_revision_subject_lifecycle(self):
        self.migrate()
        self.db.execute('UPDATE content_variants SET deleted_at=?,updated_at=? WHERE id=?',(NOW+1,NOW+1,self.v1))
        self.assertEqual('deleted',self.db.execute("SELECT lifecycle_state FROM revision_subjects WHERE subject_type='content_variant' AND subject_id=?",(self.v1,)).fetchone()[0])
        with self.assertRaises(sqlite3.IntegrityError):
            self.add_revision('content_variant',self.v1,self.p1)

    def test_04b_deleted_ancestor_blocks_revision_even_if_child_registry_row_is_stale(self):
        self.migrate()
        self.db.execute('UPDATE works SET deleted_at=?,updated_at=? WHERE id=?',(NOW+1,NOW+1,self.w1))
        with self.assertRaises(sqlite3.IntegrityError):
            self.add_revision('story_node',self.n1,self.p1)

    def test_05_revision_requires_registered_target_and_matching_project(self):
        self.migrate()
        with self.assertRaises(sqlite3.IntegrityError):
            self.add_revision('not_registered',uid(),self.p1)
        with self.assertRaises(sqlite3.IntegrityError):
            self.add_revision('story_node',self.n1,uid())

    def test_06_project_revision_subject_uses_project_as_scope(self):
        self.migrate()
        rid = self.add_revision('project',self.p1,self.p1)
        self.assertIsNotNone(self.db.execute('SELECT id FROM revisions WHERE id=?',(rid,)).fetchone())

    def test_07_revision_number_is_unique_and_monotonic(self):
        self.migrate()
        self.add_revision('story_node',self.n1,self.p1,1)
        with self.assertRaises(sqlite3.IntegrityError):
            self.add_revision('story_node',self.n1,self.p1,1)
        with self.assertRaises(sqlite3.IntegrityError):
            self.add_revision('story_node',self.n1,self.p1,3)
        self.add_revision('story_node',self.n1,self.p1,2)

    def test_08_revision_parent_must_match_subject_project_and_environment(self):
        self.migrate()
        parent = self.add_revision('story_node',self.n1,self.p1,1)
        self.add_revision('story_node',self.n1,self.p1,2,parent_revision_id=parent)
        with self.assertRaises(sqlite3.IntegrityError):
            self.add_revision('story_node',self.n1,self.p1,3,parent_revision_id=parent,environment='staging')

    def test_09_revision_is_immutable_and_append_only(self):
        self.migrate()
        rid = self.add_revision('story_node',self.n1,self.p1)
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute('UPDATE revisions SET operation_summary=? WHERE id=?',('rewrite',rid))
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute('DELETE FROM revisions WHERE id=?',(rid,))

    def test_10_legacy_revision_rows_are_mapped_and_hash_quarantined(self):
        legacy_id = uid(); snap='{"old":"snapshot"}'
        self.db.execute('''INSERT INTO revisions(id,entity_type,entity_id,revision_number,transaction_id,
            checkpoint_type,operation_summary,snapshot_json,source,created_at)
            VALUES(?,?,?,?,?,?,?,?,?,?)''',
            (legacy_id,'story_node',self.n1,1,uid(),'manual','legacy note',snap,'user',NOW))
        self.migrate()
        row = self.db.execute('''SELECT environment_id,project_id,subject_type,subject_id,
            revision_number,revision_kind,snapshot_json,snapshot_hash,integrity_status
            FROM revisions WHERE id=?''',(legacy_id,)).fetchone()
        self.assertEqual(('development',self.p1,'story_node',self.n1,1,'manual',snap,None,'legacy_unverified'),row)
        digest=hashlib.sha256(snap.encode('utf-8')).hexdigest()
        self.db.execute("UPDATE revisions SET snapshot_hash=?,integrity_status='verified' WHERE id=?",(digest,legacy_id))
        self.assertEqual('verified',self.db.execute('SELECT integrity_status FROM revisions WHERE id=?',(legacy_id,)).fetchone()[0])
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute("UPDATE revisions SET snapshot_hash=? WHERE id=?",('0'*64,legacy_id))

    def test_11_legacy_project_work_variant_document_revision_scope_mapping(self):
        legacy = [
            ('project', self.p1),
            ('work', self.w1),
            ('content_variant', self.v1),
            ('document', self.d1),
        ]
        ids = {}
        for typ, target in legacy:
            rid = uid(); ids[typ] = rid
            self.db.execute('''INSERT INTO revisions(id,entity_type,entity_id,revision_number,checkpoint_type,
                snapshot_json,source,created_at) VALUES(?,?,?,?,?,?,?,?)''',
                (rid, typ, target, 1, 'manual', '{}', 'user', NOW))
        self.migrate()
        for typ, target in legacy:
            row = self.db.execute('SELECT project_id,subject_type,subject_id FROM revisions WHERE id=?',(ids[typ],)).fetchone()
            self.assertEqual((self.p1,typ,target),row)
            registry = self.db.execute('SELECT project_id FROM revision_subjects WHERE subject_type=? AND subject_id=?',(typ,target)).fetchone()
            self.assertEqual((None if typ=='project' else self.p1,),registry)

    def test_12_unknown_legacy_revision_target_fails_closed_and_rolls_back(self):
        self.db.execute('''INSERT INTO revisions(id,entity_type,entity_id,revision_number,checkpoint_type,
            snapshot_json,source,created_at) VALUES(?,?,?,?,?,?,?,?)''',
            (uid(),'mystery',uid(),1,'manual','{}','user',NOW))
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.executescript('BEGIN IMMEDIATE;\n'+D10_DDL+'\nCOMMIT;')
        self.db.rollback()
        self.assertIsNotNone(self.db.execute("SELECT name FROM sqlite_master WHERE type='table' AND name='revisions'").fetchone())
        self.assertIsNone(self.db.execute("SELECT name FROM sqlite_master WHERE type='table' AND name='revision_subjects'").fetchone())

    def test_13_unbound_document_is_not_registered_as_project_revision_subject(self):
        self.migrate()
        d2=uid()
        self.db.execute('INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?,NULL,?,?,?)',(d2,'Unbound',NOW,NOW))
        self.assertIsNone(self.db.execute("SELECT 1 FROM revision_subjects WHERE subject_type='document' AND subject_id=?",(d2,)).fetchone())

    def test_14_session_requires_at_least_one_concrete_target(self):
        self.migrate()
        with self.assertRaises(sqlite3.IntegrityError):
            self.add_session()

    def test_15_session_document_and_variant_must_match_project_and_work(self):
        self.migrate()
        sid=self.add_session(self.d1,self.v1)
        self.assertIsNotNone(sid)
        p2,w2,t2,l2,n2,v2,d2=[uid() for _ in range(7)]
        self.db.execute('INSERT INTO projects(id,name,created_at,updated_at) VALUES(?,?,?,?)',(p2,'P2',NOW,NOW))
        self.db.execute('INSERT INTO works(id,project_id,name,work_type,created_at,updated_at) VALUES(?,?,?,?,?,?)',(w2,p2,'W2','novel',NOW,NOW))
        self.db.execute('INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?,?,?,?,?)',(t2,p2,'T2',NOW,NOW))
        self.db.execute('INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at) VALUES(?,?,?,?,?,?)',(l2,t2,0,'Root',NOW,NOW))
        self.db.execute('INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at) VALUES(?,?,?,?,?,?,?)',(n2,w2,t2,l2,'N2',NOW,NOW))
        self.db.execute('INSERT INTO content_variants(id,node_id,name,created_at,updated_at) VALUES(?,?,?,?,?)',(v2,n2,'V2',NOW,NOW))
        self.db.execute('INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?,?,?,?,?)',(d2,w2,'D2',NOW,NOW))
        with self.assertRaises(sqlite3.IntegrityError):
            self.add_session(self.d1,v2,self.p1)
        with self.assertRaises(sqlite3.IntegrityError):
            self.add_session(self.d1,None,p2)

    def test_16_session_cannot_target_unbound_document(self):
        self.migrate()
        d2=uid(); self.db.execute('INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?,NULL,?,?,?)',(d2,'Unbound',NOW,NOW))
        with self.assertRaises(sqlite3.IntegrityError):
            self.add_session(document_id=d2)

    def test_17_base_revision_must_match_session_project_and_environment(self):
        self.migrate()
        rid=self.add_revision('story_node',self.n1,self.p1)
        sid=self.add_session(document_id=self.d1,base_revision_id=rid)
        self.assertIsNotNone(sid)
        with self.assertRaises(sqlite3.IntegrityError):
            self.add_session(document_id=self.d1,environment='staging',base_revision_id=rid)

    def test_18_edit_operation_requires_open_session_and_unique_sequence(self):
        self.migrate(); sid=self.add_session(document_id=self.d1)
        def op(seq, command=None):
            self.db.execute('''INSERT INTO edit_operations(id,environment_id,project_id,session_id,transaction_id,
              operation_group_id,sequence_no,target_type,target_id,operation_type,operation_data_json,
              inverse_data_json,status,source,command_id,created_at)
              VALUES(?,?,?,?,?,?,?,?,?,?,?,?,'applied','user',?,?)''',
              (uid(),'development',self.p1,sid,'tx1','grp1',seq,'document',self.d1,'set_title','{"x":1}','{"x":0}',command,NOW))
        op(1,'cmd-1')
        with self.assertRaises(sqlite3.IntegrityError): op(1,'cmd-2')
        with self.assertRaises(sqlite3.IntegrityError): op(2,'cmd-1')
        self.db.execute("UPDATE edit_sessions SET status='closed',closed_at=?,revision=revision+1 WHERE id=?",(NOW+1,sid))
        with self.assertRaises(sqlite3.IntegrityError): op(2,'cmd-3')

    def test_19_operation_transaction_group_mismatch_is_rejected(self):
        self.migrate(); sid=self.add_session(document_id=self.d1)
        values=(uid(),'development',self.p1,sid,'tx1','grp1',1,'document',self.d1,'set_title','{}',None,'user',None,NOW)
        self.db.execute('''INSERT INTO edit_operations(id,environment_id,project_id,session_id,transaction_id,operation_group_id,
          sequence_no,target_type,target_id,operation_type,operation_data_json,inverse_data_json,source,command_id,created_at)
          VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)''',values)
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute('''INSERT INTO edit_operations(id,environment_id,project_id,session_id,transaction_id,operation_group_id,
              sequence_no,target_type,target_id,operation_type,operation_data_json,inverse_data_json,source,command_id,created_at)
              VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)''',
              (uid(),'development',self.p1,sid,'tx2','grp1',2,'document',self.d1,'set_title','{}',None,'user',None,NOW))

    def test_20_checkpoint_target_must_match_session_and_autosave_is_not_revision(self):
        self.migrate(); sid=self.add_session(document_id=self.d1,variant_id=self.v1)
        before=self.db.execute('SELECT count(*) FROM revisions').fetchone()[0]
        self.db.execute('''INSERT INTO save_checkpoints(id,environment_id,project_id,session_id,checkpoint_no,
          entity_type,entity_id,base_revision,last_operation_sequence,buffer_json,buffer_ref,buffer_hash,
          payload_schema_version,status,idempotency_key,created_at,updated_at)
          VALUES(?,?,?,?,?,'document',?,?,0,'{"draft":"buffer"}',NULL,?,1,'available','cp-1',?,?)''',
          (uid(),'development',self.p1,sid,1,self.d1,1,'a'*64,NOW,NOW))
        self.assertEqual(before,self.db.execute('SELECT count(*) FROM revisions').fetchone()[0])
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute('''INSERT INTO save_checkpoints(id,environment_id,project_id,session_id,checkpoint_no,
              entity_type,entity_id,base_revision,last_operation_sequence,buffer_json,buffer_ref,buffer_hash,
              payload_schema_version,status,idempotency_key,created_at,updated_at)
              VALUES(?,?,?,?,?,'content_variant',?,?,0,'{}',NULL,?,1,'available','cp-2',?,?)''',
              (uid(),'development',self.p1,sid,2,self.d1,1,'b'*64,NOW,NOW))

    def test_21_checkpoint_consumption_is_one_way_and_payload_immutable(self):
        self.migrate(); sid=self.add_session(document_id=self.d1)
        cp=uid()
        self.db.execute('''INSERT INTO save_checkpoints(id,environment_id,project_id,session_id,checkpoint_no,
          entity_type,entity_id,base_revision,last_operation_sequence,buffer_json,buffer_ref,buffer_hash,
          payload_schema_version,status,idempotency_key,created_at,updated_at)
          VALUES(?,?,?,?,?,'document',?,?,0,'{}',NULL,?,1,'available','once',?,?)''',
          (cp,'development',self.p1,sid,1,self.d1,1,'c'*64,NOW,NOW))
        self.db.execute("UPDATE save_checkpoints SET status='consumed',consumed_at=?,recovery_transaction_id=? WHERE id=?",(NOW+1,'recover-1',cp))
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute("UPDATE save_checkpoints SET status='available',consumed_at=NULL,recovery_transaction_id=NULL WHERE id=?",(cp,))
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute("UPDATE save_checkpoints SET buffer_json='{}' WHERE id=?",(cp,))

    def test_22_revision_subject_cannot_be_deleted_while_history_exists(self):
        self.migrate(); self.add_revision('story_node',self.n1,self.p1)
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute("DELETE FROM revision_subjects WHERE subject_type='story_node' AND subject_id=?",(self.n1,))

    def test_23_project_scope_move_is_rejected_when_revision_exists(self):
        self.migrate(); self.add_revision('story_node',self.n1,self.p1)
        p2,w2,t2,l2=[uid() for _ in range(4)]
        self.db.execute('INSERT INTO projects(id,name,created_at,updated_at) VALUES(?,?,?,?)',(p2,'P2',NOW,NOW))
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute('UPDATE works SET project_id=?,updated_at=? WHERE id=?',(p2,NOW+1,self.w1))

    def test_24_foreign_key_check_after_full_fixture_is_clean(self):
        self.migrate(); self.add_session(document_id=self.d1,variant_id=self.v1)
        self.assertEqual([],self.db.execute('PRAGMA foreign_key_check').fetchall())


if __name__ == '__main__':
    unittest.main(verbosity=2)
