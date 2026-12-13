use super::*;
use crate::{checkpoints, creative_recovery, history, manuscripts, screenplay};

pub(super) const PROJECT: &str = "11111111-2222-4333-8444-000000003001";
pub(super) const ACTOR: &str = "11111111-2222-4333-8444-000000003002";
const SECOND_ACTOR: &str = "11111111-2222-4333-8444-000000003003";

fn id() -> String {
    ids::new_id().unwrap()
}

pub(super) fn fixture() -> (Connection, manuscripts::Work) {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;
        CREATE TEMP TABLE vss_migration_context(singleton INTEGER PRIMARY KEY,environment_id TEXT);
        INSERT INTO vss_migration_context VALUES(1,'development');",
    )
    .unwrap();
    for sql in [
        include_str!(
            "../../../../../crates/migration-runner/database/schema_vss_p0_baseline_retrieved_20261115.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/002_d10_history.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/003_command_receipts.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/004_document_work_scope.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/005_d09_assets.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/006_work_metadata.sql"
        ),
    ] {
        db.execute_batch(sql).unwrap();
    }
    db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'隔离项目',1,1)",
        [PROJECT],
    )
    .unwrap();
    let work = save::create_work(&mut db, PROJECT, ACTOR, "合成作品", &id()).unwrap();
    (db, work)
}

fn request(doc: &str, revision: i64, title: &str) -> Rename {
    Rename::new(PROJECT.into(), doc.into(), title.into(), revision, id()).unwrap()
}

fn grant(db: &Connection, request: &Rename, purpose: Purpose) -> Approval {
    approve(
        "lease-01",
        ACTOR,
        purpose,
        request,
        read_document(db, PROJECT, &request.document_id).unwrap(),
        |_| true,
    )
    .unwrap()
}

fn count(db: &Connection) -> i64 {
    db.query_row(
        "SELECT count(*) FROM command_receipts WHERE command_type='document.rename'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn rejects_impersonation_unrecognized_paths_and_duplicate_input() {
    let body = format!(
        r#"{{"schemaVersion":1,"environmentId":"development","command":{{"type":"previewRename","projectId":"{PROJECT}","documentId":"{}","title":"新稿"}}}}"#,
        id()
    );
    assert!(matches!(
        parse(body.as_bytes()),
        Ok(Call::PreviewRename { .. })
    ));
    for rejected in [
        body.replace(r#""title":"新稿""#, r#""title":"新稿","actor":"fake""#),
        body.replace(r#""title":"新稿""#, r#""title":"新稿","path":"C:/foreign""#),
        body.replace(r#""title":"新稿""#, r#""title":"新稿","title":"替换""#),
        body.replace(r#""schemaVersion":1"#, r#""schemaVersion":1.0"#),
    ] {
        assert_eq!(parse(rejected.as_bytes()).err().as_deref(), Some(INVALID));
    }
    assert_eq!(
        parse(body.replace("development", "production").as_bytes())
            .err()
            .as_deref(),
        Some("ENVIRONMENT_MISMATCH")
    );
    assert!(title("普通\u{202e}反转").is_err());
    assert!(title("菜单\n确认").is_err());
    assert_eq!(title("  新稿  ").unwrap(), "新稿");
}

#[test]
fn permission_lease_snapshot_and_d10_receipt_control_mutation_and_recovery() {
    let (mut db, work) = fixture();
    let rename = request(&work.document_id, 1, "第一份批准改名");
    let initial = read_document(&db, PROJECT, &work.document_id).unwrap();
    assert_eq!(
        approve(
            "lease-01",
            ACTOR,
            Purpose::Execute,
            &rename,
            initial.clone(),
            |_| false
        )
        .err()
        .as_deref(),
        Some(DENIED)
    );
    let stale = grant(&db, &rename, Purpose::Execute);
    assert_eq!(
        operate(
            &mut db,
            PROJECT,
            "lease-new",
            ACTOR,
            Purpose::Execute,
            &rename,
            stale
        )
        .err()
        .as_deref(),
        Some(DENIED)
    );
    let stale = grant(&db, &rename, Purpose::Execute);
    assert_eq!(
        operate(
            &mut db,
            PROJECT,
            "lease-01",
            SECOND_ACTOR,
            Purpose::Execute,
            &rename,
            stale
        )
        .err()
        .as_deref(),
        Some(DENIED)
    );
    let original_grant = grant(&db, &rename, Purpose::Execute);
    db.execute(
        "UPDATE documents SET title='临时外部变化' WHERE id=?1",
        [&work.document_id],
    )
    .unwrap();
    assert_eq!(
        operate(
            &mut db,
            PROJECT,
            "lease-01",
            ACTOR,
            Purpose::Execute,
            &rename,
            original_grant
        )
        .err()
        .as_deref(),
        Some(CONFLICT)
    );
    db.execute(
        "UPDATE documents SET title=?1 WHERE id=?2",
        params![initial.title, work.document_id],
    )
    .unwrap();
    let lookup = grant(&db, &rename, Purpose::Recover);
    assert!(
        operate(
            &mut db,
            PROJECT,
            "lease-01",
            ACTOR,
            Purpose::Recover,
            &rename,
            lookup
        )
        .unwrap()
        .is_none()
    );
    assert_eq!(count(&db), 0);
    db.execute_batch(
        "CREATE TRIGGER deny_cli_receipt BEFORE INSERT ON command_receipts
        WHEN NEW.command_type='document.rename' BEGIN SELECT RAISE(ABORT,'synthetic'); END;",
    )
    .unwrap();
    let first = grant(&db, &rename, Purpose::Execute);
    assert!(
        operate(
            &mut db,
            PROJECT,
            "lease-01",
            ACTOR,
            Purpose::Execute,
            &rename,
            first
        )
        .is_err()
    );
    assert_eq!(
        read_document(&db, PROJECT, &work.document_id).unwrap(),
        initial
    );
    assert_eq!(count(&db), 0);
    db.execute_batch("DROP TRIGGER deny_cli_receipt").unwrap();
    let first = grant(&db, &rename, Purpose::Execute);
    let saved = operate(
        &mut db,
        PROJECT,
        "lease-01",
        ACTOR,
        Purpose::Execute,
        &rename,
        first,
    )
    .unwrap()
    .unwrap();
    assert!(!saved.replayed);
    assert_eq!(count(&db), 1);

    let subsequent = request(&work.document_id, 2, "第二份已批准标题");
    let approved = grant(&db, &subsequent, Purpose::Execute);
    operate(
        &mut db,
        PROJECT,
        "lease-01",
        ACTOR,
        Purpose::Execute,
        &subsequent,
        approved,
    )
    .unwrap();
    let recovered = grant(&db, &rename, Purpose::Recover);
    let replay = operate(
        &mut db,
        PROJECT,
        "lease-01",
        ACTOR,
        Purpose::Recover,
        &rename,
        recovered,
    )
    .unwrap()
    .unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.result_json, saved.result_json);
    assert_eq!(
        read_document(&db, PROJECT, &work.document_id)
            .unwrap()
            .title,
        "第二份已批准标题"
    );
    assert_eq!(count(&db), 2);
    let origin:(String,String)=db.query_row("SELECT source,json_extract(operation_data_json,'$.origin') FROM edit_operations WHERE command_id=?1",
        [&rename.command_id],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
    assert_eq!(origin, ("system".into(), "desktop_cli".into()));
}

#[test]
fn renaming_keeps_saved_manuscript_and_its_history_readable() {
    let (mut db, work) = fixture();
    let script = screenplay::create(&mut db, PROJECT, ACTOR, &work.id, "并存剧本", &id()).unwrap();
    let chapter = &work.chapters[0].id;
    save::save(
        &mut db,
        PROJECT,
        ACTOR,
        save::Edit {
            document: &work.document_id,
            chapter: Some(chapter),
            expected: 1,
            text: "正文与标题分开保留。\r\n😀",
            command: &id(),
        },
    )
    .unwrap();
    let renamed = request(&work.document_id, 2, "独立文档标题");
    let approved = grant(&db, &renamed, Purpose::Execute);
    operate(
        &mut db,
        PROJECT,
        "lease-01",
        ACTOR,
        Purpose::Execute,
        &renamed,
        approved,
    )
    .unwrap();
    let stored = manuscripts::get(&db, PROJECT, &work.document_id).unwrap();
    assert_eq!(stored.revision, 3);
    assert_eq!(stored.chapters[0].text, "正文与标题分开保留。\r\n😀");
    let history = history::list(&db, PROJECT, &work.document_id, chapter).unwrap();
    assert!(history.iter().any(|row| row.entry.kind == "automatic"
        || row.edits.iter().any(|entry| entry.kind == "automatic")));
    let sibling = screenplay::get(&db, PROJECT, &script.document_id).unwrap();
    assert_eq!(
        (sibling.title, sibling.revision),
        (script.title, script.revision)
    );
}

#[test]
fn approved_document_rename_cannot_displace_drafts_or_recover_from_an_archived_target() {
    let (mut db, work) = fixture();
    let novel = request(&work.document_id, work.revision, "获批准的文稿名称");
    let lease = "lease-01";
    let approved = grant(&db, &novel, Purpose::Execute);
    checkpoints::stage(
        &mut db,
        PROJECT,
        ACTOR,
        save::Edit {
            document: &work.document_id,
            chapter: Some(&work.chapters[0].id),
            expected: work.revision,
            text: "等待恢复的小说草稿",
            command: &id(),
        },
    )
    .unwrap();
    assert_eq!(
        operate(
            &mut db,
            PROJECT,
            lease,
            ACTOR,
            Purpose::Execute,
            &novel,
            approved
        )
        .err()
        .as_deref(),
        Some(CONFLICT)
    );
    assert_eq!(
        checkpoints::pending(&db, PROJECT, ACTOR, &work).unwrap()[0].text,
        "等待恢复的小说草稿"
    );

    let script = screenplay::create(&mut db, PROJECT, ACTOR, &work.id, "原剧本", &id()).unwrap();
    let screenplay_rename = request(&script.document_id, script.revision, "新剧本名称");
    let approved = grant(&db, &screenplay_rename, Purpose::Execute);
    let mut lines = script.lines.clone();
    lines[0].text = "等待恢复的剧本草稿".into();
    creative_recovery::stage(
        &mut db,
        PROJECT,
        ACTOR,
        &creative_recovery::Stage {
            project_id: PROJECT.into(),
            command_id: id(),
            body: creative_recovery::Body::Screenplay {
                work_id: work.id.clone(),
                document_id: script.document_id.clone(),
                expected_revision: script.revision,
                lines,
            },
        },
    )
    .unwrap();
    assert_eq!(
        operate(
            &mut db,
            PROJECT,
            lease,
            ACTOR,
            Purpose::Execute,
            &screenplay_rename,
            approved
        )
        .err()
        .as_deref(),
        Some(CONFLICT)
    );
    let lookup = grant(&db, &screenplay_rename, Purpose::Recover);
    db.execute(
        "UPDATE documents SET status='archived' WHERE id=?1",
        [&script.document_id],
    )
    .unwrap();
    assert!(read_document(&db, PROJECT, &script.document_id).is_err());
    assert!(
        documents(&db, PROJECT)
            .unwrap()
            .iter()
            .all(|doc| doc.id != script.document_id)
    );
    assert_eq!(
        operate(
            &mut db,
            PROJECT,
            lease,
            ACTOR,
            Purpose::Recover,
            &screenplay_rename,
            lookup
        )
        .err()
        .as_deref(),
        Some(MISSING)
    );
    assert_eq!(count(&db), 0);
}

#[test]
fn no_argument_commands_require_an_exact_envelope_and_never_accept_extra_authority() {
    for kind in ["status", "listProjects"] {
        let request = |command: Value| {
            serde_json::to_vec(
                &json!({"schemaVersion":1,"environmentId":"development","command":command}),
            )
            .unwrap()
        };
        assert!(parse(&request(json!({"type":kind}))).is_ok());
        for extra in ["actor", "projectId", "token", "path", "consent"] {
            let mut command = json!({"type":kind});
            command[extra] = json!("not permitted");
            assert!(matches!(parse(&request(command)), Err(code) if code==INVALID));
        }
    }
    let duplicate=br#"{"schemaVersion":1,"environmentId":"development","command":{"type":"status","type":"listProjects"}}"#;
    assert!(matches!(parse(duplicate), Err(code) if code==INVALID));
}

#[test]
fn a_node_script_cli_rename_is_replayable_and_makes_the_open_editor_stale() {
    let (mut db, project, actor, script, creation) = screenplay::node::cli_fixture();
    let lease = "cli-node-script";
    let change = Rename::new(
        project.clone(),
        script.document_id.clone(),
        "雨夜站台".into(),
        script.revision,
        id(),
    )
    .unwrap();
    let rename = |db: &mut Connection, purpose| {
        let observed = read_document(db, &project, &script.document_id).unwrap();
        let approval = approve(lease, &actor, purpose, &change, observed, |d| {
            d.id == script.document_id
        })
        .unwrap();
        operate(db, &project, lease, &actor, purpose, &change, approval)
            .unwrap()
            .unwrap()
    };
    let saved = rename(&mut db, Purpose::Execute);
    assert!(!saved.replayed);
    let checked = rename(&mut db, Purpose::Recover);
    assert!(checked.replayed);
    assert_eq!(saved.result_json, checked.result_json);
    let current = screenplay::node::create(&mut db, &project, &actor, &creation).unwrap();
    assert_eq!(current.title, "雨夜站台");
    assert_eq!(current.lines, script.lines);
    assert_eq!(current.revision, script.revision + 1);
    let mut edit = screenplay::Request {
        kind: script.kind,
        project_id: project.clone(),
        work_id: script.work_id.clone(),
        document_id: script.document_id.clone(),
        expected_revision: script.revision,
        command_id: id(),
        lines: script.lines,
    };
    edit.lines[0].text = "新动作".into();
    assert_eq!(
        screenplay::save(&mut db, &project, &actor, &edit).unwrap_err(),
        CONFLICT
    );
    edit.expected_revision = current.revision;
    edit.command_id = id();
    screenplay::save(&mut db, &project, &actor, &edit).unwrap();
    let history =
        crate::screenplay_history::list(&db, &project, &script.work_id, &script.document_id)
            .unwrap();
    assert_eq!(history[0].snapshot.title, "雨夜站台");
    assert_eq!(history.last().unwrap().snapshot.title, script.title);
    assert_eq!(count(&db), 1);
}
