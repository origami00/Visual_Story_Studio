use super::*;
use crate::lineage::sha256;
use rusqlite::{OptionalExtension, Transaction, params};

// Fixed canonical payload from the archived 003 fixture. Full command-envelope
// canonicalization and caller authorization belong to the future service.
const PAYLOAD: &[u8] = br#"{"title":"new"}"#;
const HASH: &str = "758406629b953cf7bfe27609686fb996b194fba23f32be0fa65bbdd92870e8ec";
const RESULT: &str = r#"{"ok":true,"revision":2}"#;

fn new_project(host: &WindowsProjectHost, directory: &str) -> ActivationReceipt {
    host.new_project(&new_operation_id().unwrap(), directory, "Command fixture")
        .unwrap()
}

fn seed_document(host: &WindowsProjectHost, project: &ActivationReceipt) {
    host.test_d09_batch(&project.registration_id, project.generation, |tx| {
        tx.execute(
            "INSERT INTO works(id,project_id,name,created_at,updated_at)
             VALUES('work',?1,'Fixture',1,1)",
            [&project.project_id],
        )
        .code(SQL)?;
        tx.execute_batch(
            "INSERT INTO documents(id,work_id,title,created_at,updated_at)
             VALUES('doc','work','old',1,1);",
        )
        .code(SQL)?;
        tx.execute(
            "INSERT INTO edit_sessions(id,environment_id,project_id,editor_type,document_id,
             started_at,last_activity_at) VALUES('session',?1,?2,'novel','doc',1,1)",
            params![host.application.environment.id(), project.project_id],
        )
        .code(SQL)?;
        Ok(())
    })
    .unwrap();
}

fn write_receipt_and_title(tx: &Transaction<'_>, env: &str, project: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO command_receipts(environment_id,project_id,command_id,session_id,
         command_type,request_hash,result_json,transaction_id,operation_group_id,operation_id,completed_at)
         VALUES(?1,?2,'command','session','document.update',?3,?4,'txn','group','primary',2)",
        params![env, project, HASH, RESULT],
    ).code(SQL)?;
    let updated = tx
        .execute(
            "UPDATE documents SET title='new',updated_at=2,revision=revision+1
         WHERE id='doc' AND revision=1",
            [],
        )
        .code(SQL)?;
    assert_eq!(updated, 1);
    Ok(())
}

fn write_primary(tx: &Transaction<'_>, env: &str, project: &str) -> Result<()> {
    tx.execute(
        r#"INSERT INTO edit_operations(id,environment_id,project_id,session_id,transaction_id,
           operation_group_id,sequence_no,target_type,target_id,operation_type,operation_data_json,
           inverse_data_json,command_id,created_at)
           VALUES('primary',?1,?2,'session','txn','group',1,'document','doc','document.update',
           '{"title":"new"}','{"title":"old"}','command',2)"#,
        params![env, project],
    )
    .code(SQL)?;
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Applied,
    Replay(String),
    IdempotencyKeyReused,
}

// A fixture-only command with a fixed id and first-write payload. Report the
// selected outcome only after the host has completed the batch.
fn submit(host: &WindowsProjectHost, project: &ActivationReceipt, digest: &str) -> Result<Outcome> {
    let env = host.application.environment.id();
    let mut outcome = Outcome::Applied;
    host.test_d09_batch(&project.registration_id, project.generation, |tx| {
        let stored = tx
            .query_row(
                "SELECT request_hash,result_json FROM command_receipts
             WHERE environment_id=?1 AND project_id=?2 AND command_id='command'",
                params![env, project.project_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()
            .code(SQL)?;
        if let Some((original, result)) = stored {
            outcome = if original == digest {
                Outcome::Replay(result)
            } else {
                Outcome::IdempotencyKeyReused
            };
            return Ok(());
        }
        assert_eq!(digest, HASH);
        write_receipt_and_title(tx, env, &project.project_id)?;
        write_primary(tx, env, &project.project_id)
    })?;
    Ok(outcome)
}

// Independently reacquire both locks and read the durable state read-only.
fn assert_state(
    host: &WindowsProjectHost,
    project: &ActivationReceipt,
    expected: (&str, i64, i64, i64),
) {
    let registry = Registry::open(host).unwrap();
    let binding = registry
        .binding_at(&project.registration_id, project.generation)
        .unwrap();
    let package = host.verified_bound(&registry, &binding).unwrap();
    let db = package.connection(true).unwrap();
    let (title, revision, receipts, operations) = db
        .query_row(
            "SELECT title,revision,(SELECT count(*) FROM command_receipts),
         (SELECT count(*) FROM edit_operations) FROM documents WHERE id='doc'",
            [],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )
        .unwrap();
    assert_eq!((title.as_str(), revision, receipts, operations), expected);
}

#[test]
fn receipt_replays_after_reopen_and_rejects_a_changed_payload() {
    assert_eq!(sha256(PAYLOAD), HASH);
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = new_project(&host, "first");
    let other = new_project(&host, "second");
    seed_document(&host, &project);
    seed_document(&host, &other);
    assert_eq!(submit(&host, &project, HASH).unwrap(), Outcome::Applied);
    drop(host);

    let reopened = fixture.host();
    assert_eq!(
        submit(&reopened, &project, HASH).unwrap(),
        Outcome::Replay(RESULT.into())
    );
    let changed = sha256(br#"{"title":"changed"}"#);
    assert_eq!(
        submit(&reopened, &project, &changed).unwrap(),
        Outcome::IdempotencyKeyReused
    );
    assert_state(&reopened, &project, ("new", 2, 1, 1));
    assert_state(&reopened, &other, ("old", 1, 0, 0));
    assert_eq!(submit(&reopened, &other, HASH).unwrap(), Outcome::Applied);
    assert_state(&reopened, &other, ("new", 2, 1, 1));
}

#[test]
fn missing_primary_and_failure_after_primary_roll_back_entire_batch() {
    let fixture = Fixture::new(Environment::Staging);
    let host = fixture.initialize();
    let project = new_project(&host, "rollback");
    seed_document(&host, &project);
    let env = host.application.environment.id();
    let missing = host
        .test_d09_batch(&project.registration_id, project.generation, |tx| {
            write_receipt_and_title(tx, env, &project.project_id)
        })
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::MigrationFkCheckFailed);
    assert_state(&host, &project, ("old", 1, 0, 0));

    let interrupted = host
        .test_d09_batch(&project.registration_id, project.generation, |tx| {
            write_receipt_and_title(tx, env, &project.project_id)?;
            write_primary(tx, env, &project.project_id)?;
            Err(invalid("synthetic interruption after primary operation"))
        })
        .unwrap_err();
    assert_eq!(interrupted.code, IDENTITY);
    assert_eq!(
        interrupted.detail,
        "synthetic interruption after primary operation"
    );
    assert_state(&host, &project, ("old", 1, 0, 0));
    assert_eq!(submit(&host, &project, HASH).unwrap(), Outcome::Applied);
    assert_state(&host, &project, ("new", 2, 1, 1));
}

#[test]
fn superseded_registration_generation_is_rejected_before_receipt_lookup() {
    let fixture = Fixture::new(Environment::Staging);
    let host = fixture.initialize();
    let original = new_project(&host, "original");
    let moved = host
        .move_project(
            &new_operation_id().unwrap(),
            &original.registration_id,
            original.generation,
            &fixture.packages(),
            "moved",
        )
        .unwrap();
    assert_eq!(moved.registration_id, original.registration_id);
    assert_eq!(moved.generation, original.generation + 1);
    seed_document(&host, &moved);
    assert_eq!(submit(&host, &moved, HASH).unwrap(), Outcome::Applied);
    let stale = host
        .test_d09_batch(&original.registration_id, original.generation, |_| {
            panic!("stale generation entered the command transaction")
        })
        .unwrap_err();
    assert_eq!(stale.code, IDENTITY);
    assert_state(&host, &moved, ("new", 2, 1, 1));
}

#[test]
fn read_receipt_has_no_operation_and_must_match_the_registered_environment() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = new_project(&host, "read");
    seed_document(&host, &project);
    let record_read = |env: &str| {
        host.test_d09_batch(&project.registration_id, project.generation, |tx| {
            tx.execute(
                "INSERT INTO command_receipts(environment_id,project_id,command_id,command_type,
                 request_hash,result_json,transaction_id,completed_at)
                 SELECT ?1,?2,'read','document.read',?3,json_object('title',title),'read-txn',2
                 FROM documents WHERE id='doc'",
                params![env, project.project_id, sha256(br#"{"id":"doc"}"#)],
            )
            .code(SQL)?;
            Ok(())
        })
    };
    let wrong_scope = record_read(Environment::Staging.id()).unwrap_err();
    assert_eq!(wrong_scope.code, ErrorCode::DatabaseIdentityMismatch);
    assert!(
        wrong_scope.detail.contains("command_receipts"),
        "{wrong_scope:?}"
    );
    assert_state(&host, &project, ("old", 1, 0, 0));

    record_read(fixture.application.environment.id()).unwrap();
    assert_state(&host, &project, ("old", 1, 1, 0));
    host.test_d09_batch(&project.registration_id, project.generation, |tx| {
        let result: String = tx
            .query_row(
                "SELECT result_json FROM command_receipts WHERE command_id='read'
             AND environment_id=?1 AND project_id=?2 AND operation_id IS NULL
             AND operation_group_id IS NULL",
                params![fixture.application.environment.id(), project.project_id],
                |r| r.get(0),
            )
            .code(SQL)?;
        assert_eq!(result, r#"{"title":"old"}"#);
        Ok(())
    })
    .unwrap();
}
