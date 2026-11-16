import hashlib
import json
import pathlib
import sqlite3
import sys
import importlib.util
import unittest
import uuid

ROOT = pathlib.Path(__file__).resolve().parents[2]
TESTS = ROOT / "database" / "tests"

D10_DDL = (ROOT / "database" / "migrations" / "002_d10_history.sql").read_text(encoding="utf-8")
ADR009_DDL = (ROOT / "database" / "migrations" / "003_command_receipts.sql").read_text(encoding="utf-8")
NOW = 1_800_000_000_100


def uid():
    return str(uuid.uuid4())


def resolve_existing_receipt(db, environment_id, project_id, command_id, request_hash):
    """Reference repository contract: replay same request, reject key reuse."""
    row = db.execute(
        """SELECT request_hash,result_json FROM command_receipts
           WHERE environment_id=? AND project_id=? AND command_id=?""",
        (environment_id, project_id, command_id),
    ).fetchone()
    if row is None:
        return None
    if row[0] != request_hash:
        raise ValueError("IDEMPOTENCY_KEY_REUSED")
    return json.loads(row[1])


class CommandReceiptTests(unittest.TestCase):
    def setUp(self):
        spec = importlib.util.spec_from_file_location(
            "vss_d10_fixture_module", TESTS / "test_d10_history_migration.py"
        )
        fixture_module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(fixture_module)
        self.fx = fixture_module.D10HistoryMigrationTests()
        self.fx.setUp()
        self.db = self.fx.db
        self.fx.migrate()
        self.db.executescript(ADR009_DDL)
        self.session_id = self.fx.add_session(document_id=self.fx.d1)
        self.db.commit()
        self.env = "development"
        self.project = self.fx.p1

    def tearDown(self):
        self.fx.tearDown()

    def insert_receipt(self, command_id, request_hash, result, operation_id=None,
                       operation_group_id=None, transaction_id=None, session_id=None):
        self.db.execute(
            """INSERT INTO command_receipts(
                 environment_id,project_id,command_id,session_id,command_type,
                 request_hash,result_json,result_schema_version,transaction_id,
                 operation_group_id,operation_id,completed_at
               ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)""",
            (self.env,self.project,command_id,session_id,"document.update",
             request_hash,json.dumps(result,separators=(",",":")),1,
             transaction_id or uid(),operation_group_id,operation_id,NOW),
        )

    def insert_operation(self, operation_id, command_id, operation_group_id,
                         transaction_id, sequence_no=1):
        self.db.execute(
            """INSERT INTO edit_operations(
                 id,environment_id,project_id,session_id,transaction_id,
                 operation_group_id,sequence_no,target_type,target_id,
                 operation_type,operation_data_json,inverse_data_json,status,
                 source,command_id,created_at
               ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
            (operation_id,self.env,self.project,self.session_id,transaction_id,
             operation_group_id,sequence_no,"document",self.fx.d1,
             "document.update",'{"title":"new"}','{"title":"old"}',
             "applied","codex",command_id,NOW),
        )

    def test_01_receipt_and_primary_operation_commit_atomically(self):
        command_id, op_id, group_id, tx = uid(),uid(),uid(),uid()
        request_hash = hashlib.sha256(b'{"title":"new"}').hexdigest()
        self.db.execute("BEGIN IMMEDIATE")
        self.insert_receipt(command_id,request_hash,{"ok":True,"revision":2},
                             op_id,group_id,tx,self.session_id)
        self.insert_operation(op_id,command_id,group_id,tx)
        self.db.commit()
        receipt = self.db.execute(
            "SELECT operation_id,operation_group_id,result_json FROM command_receipts WHERE command_id=?",
            (command_id,),
        ).fetchone()
        self.assertEqual(op_id,receipt[0])
        self.assertEqual(group_id,receipt[1])
        self.assertEqual({"ok":True,"revision":2},json.loads(receipt[2]))
        self.assertEqual([],self.db.execute("PRAGMA foreign_key_check").fetchall())

    def test_02_same_key_and_same_hash_replays_original_result(self):
        command_id, request_hash = uid(),hashlib.sha256(b"same request").hexdigest()
        self.insert_receipt(command_id,request_hash,{"ok":True,"value":"original"})
        replay = resolve_existing_receipt(self.db,self.env,self.project,command_id,request_hash)
        self.assertEqual({"ok":True,"value":"original"},replay)

    def test_03_same_key_with_different_hash_is_rejected(self):
        command_id = uid()
        self.insert_receipt(command_id,hashlib.sha256(b"request A").hexdigest(),{"ok":True})
        with self.assertRaisesRegex(ValueError,"IDEMPOTENCY_KEY_REUSED"):
            resolve_existing_receipt(self.db,self.env,self.project,command_id,
                                     hashlib.sha256(b"request B").hexdigest())

    def test_04_primary_edit_operation_without_prior_receipt_is_rejected(self):
        with self.assertRaisesRegex(sqlite3.IntegrityError,"requires matching command receipt"):
            self.insert_operation(uid(),uid(),uid(),uid())

    def test_05_receipt_with_missing_operation_fails_at_commit(self):
        command_id, op_id, group_id, tx = uid(),uid(),uid(),uid()
        self.db.execute("BEGIN IMMEDIATE")
        self.insert_receipt(command_id,hashlib.sha256(b"x").hexdigest(),{"ok":True},
                             op_id,group_id,tx,self.session_id)
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.commit()
        self.db.rollback()
        self.assertEqual(0,self.db.execute(
            "SELECT count(*) FROM command_receipts WHERE command_id=?",(command_id,)
        ).fetchone()[0])

    def test_06_receipt_is_immutable(self):
        command_id = uid()
        self.insert_receipt(command_id,hashlib.sha256(b"read").hexdigest(),{"ok":True})
        with self.assertRaisesRegex(sqlite3.IntegrityError,"immutable"):
            self.db.execute("UPDATE command_receipts SET result_json='{}' WHERE command_id=?",(command_id,))
        with self.assertRaisesRegex(sqlite3.IntegrityError,"immutable"):
            self.db.execute("DELETE FROM command_receipts WHERE command_id=?",(command_id,))

    def test_07_idempotency_scope_is_project_and_environment(self):
        command_id = uid()
        digest = hashlib.sha256(b"same").hexdigest()
        self.insert_receipt(command_id,digest,{"scope":"development"})
        self.db.execute(
            """INSERT INTO command_receipts(
                 environment_id,project_id,command_id,command_type,request_hash,
                 result_json,result_schema_version,transaction_id,completed_at
               ) VALUES(?,?,?,?,?,?,?,?,?)""",
            ("staging",self.project,command_id,"document.update",digest,'{"scope":"staging"}',1,uid(),NOW),
        )
        other_project = uid()
        self.db.execute(
            "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?,?,?,?)",
            (other_project,"Other Project",NOW,NOW),
        )
        self.db.execute(
            """INSERT INTO command_receipts(
                 environment_id,project_id,command_id,command_type,request_hash,
                 result_json,result_schema_version,transaction_id,completed_at
               ) VALUES(?,?,?,?,?,?,?,?,?)""",
            (self.env,other_project,command_id,"document.update",digest,'{"scope":"other-project"}',1,uid(),NOW),
        )
        self.assertEqual(3,self.db.execute(
            "SELECT count(*) FROM command_receipts WHERE command_id=?",(command_id,)
        ).fetchone()[0])

    def test_08_multi_operation_command_uses_one_primary_operation(self):
        command_id, root_op, child_op, group_id, tx = uid(),uid(),uid(),uid(),uid()
        digest = hashlib.sha256(b"compound edit").hexdigest()
        self.db.execute("BEGIN IMMEDIATE")
        self.insert_receipt(command_id,digest,{"ok":True},root_op,group_id,tx,self.session_id)
        self.insert_operation(root_op,command_id,group_id,tx,1)
        self.insert_operation(child_op,None,group_id,tx,2)
        self.db.commit()
        rows=self.db.execute(
            "SELECT command_id,operation_group_id FROM edit_operations WHERE operation_group_id=? ORDER BY sequence_no",
            (group_id,),
        ).fetchall()
        self.assertEqual([(command_id,group_id),(None,group_id)],rows)


    def test_09_receipt_cannot_claim_an_existing_non_primary_operation(self):
        operation_id, group_id, tx = uid(),uid(),uid()
        self.insert_operation(operation_id,None,group_id,tx)
        with self.assertRaisesRegex(sqlite3.IntegrityError,"matching primary command operation"):
            self.insert_receipt(uid(),hashlib.sha256(b"bad bind").hexdigest(),
                                {"ok":True},operation_id,group_id,tx,self.session_id)



if __name__ == "__main__":
    unittest.main()
