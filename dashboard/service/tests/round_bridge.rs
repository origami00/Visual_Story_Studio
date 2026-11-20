#![cfg(windows)]

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::{fs, path::Path, process::Command};
use vss_dashboard_service::{
    Environment, EventSourceKind, InitialTaskStatus, NewEventSource, NewProject, NewTask,
    RoundStore, StoreIdentity,
    reports::{self, Binding, Create, EntryKind, Finalize, ReportError},
};

const PROJECT: &str = "10000000-0000-4000-8000-000000000005";
const TASK: &str = "20000000-0000-4000-8000-000000000005";
const OTHER_TASK: &str = "20000000-0000-4000-8000-000000000006";
const SESSION: &str = "30000000-0000-4000-8000-000000000005";
const OTHER_SESSION: &str = "30000000-0000-4000-8000-000000000006";
const SOURCE: &str = "native-bridge-test";
const PRINCIPAL: &str = "synthetic-operator";
const DECLARATION: &str = "合成工作树导出声明";
const FILE: &str = "说明.txt";
const PATH_MARKER: &str = "synthetic-private-bridge-root";
const ARGV_MARKER: &str = "synthetic-bridge-argv";
const SCHEMA: &str = "vss.development-session.bridge";

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git.exe")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

struct NativeExport {
    bytes: Vec<u8>,
    document: Value,
    head: String,
}

fn native_export(object_format: &str) -> NativeExport {
    let temp = tempfile::Builder::new()
        .prefix(PATH_MARKER)
        .tempdir()
        .unwrap();
    let base = temp.path().join("base");
    let worktree = temp.path().join("linked");
    fs::create_dir(&base).unwrap();
    git(
        &base,
        &[
            "init",
            "--template=",
            "--initial-branch=bridge-base",
            &format!("--object-format={object_format}"),
        ],
    );
    fs::write(base.join(FILE), "initial\n").unwrap();
    git(&base, &["add", "--", FILE]);
    git(
        &base,
        &[
            "-c",
            "user.name=Synthetic Bridge",
            "-c",
            "user.email=bridge@example.invalid",
            "commit",
            "--no-gpg-sign",
            "-m",
            "synthetic fixture",
        ],
    );
    let head = git(&base, &["rev-parse", "HEAD"]);
    git(
        &base,
        &[
            "worktree",
            "add",
            "-b",
            "bridge-linked",
            worktree.to_str().unwrap(),
        ],
    );
    fs::write(worktree.join(FILE), "changed in linked worktree\n").unwrap();
    git(&worktree, &["add", "--", FILE]);
    git(
        &base,
        &["config", &format!("filter.{ARGV_MARKER}.required"), "true"],
    );

    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/development/Export-DevelopmentSession.ps1");
    let package = temp.path().join("export.json");
    let output = Command::new("pwsh.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-File"])
        .arg(script)
        .args(["-TaskId", "QA-1", "-RoleId", "E02", "-SessionId", SESSION])
        .arg("-RepositoryPath")
        .arg(&worktree)
        .arg("-OutputPath")
        .arg(&package)
        .args(["-DeclaredSummary", DECLARATION])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "native bridge export failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = fs::read(package).unwrap();
    let raw = std::str::from_utf8(&bytes).unwrap();
    assert!(raw.contains(PATH_MARKER));
    assert!(raw.contains(ARGV_MARKER));
    let document: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(document["schema"], SCHEMA);
    assert_eq!(document["version"], "0.1");
    assert_eq!(document["schemaStatus"], "proposed");
    assert_eq!(document["GitSnapshot"]["head"], head);
    assert_eq!(document["GitSnapshot"]["branch"], "bridge-linked");
    assert_eq!(document["GitSnapshot"]["stagedDiffNames"], json!([FILE]));
    assert_eq!(
        document["FileChange"],
        json!([{"path": FILE, "status": "M "}])
    );
    assert_eq!(
        document["GitSnapshot"]["worktreePorcelainRecords"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|record| record.as_str().unwrap().starts_with("worktree "))
            .count(),
        2
    );
    assert_eq!(document["DevelopmentReport"]["B"]["summary"], DECLARATION);
    // Imported bytes outlive the paths from which the exporter observed Git.
    temp.close().unwrap();
    assert!(!worktree.exists());

    NativeExport {
        bytes,
        document,
        head,
    }
}

async fn initialize(db: &Path, identity: &StoreIdentity) -> (RoundStore, Binding) {
    let mut store = RoundStore::create(db, identity).await.unwrap();
    store
        .register_project(NewProject {
            project_id: PROJECT,
            repository_id: "synthetic-bridge",
            name: "Synthetic bridge",
        })
        .await
        .unwrap();
    for (task_uuid, task_id) in [(TASK, "QA-1"), (OTHER_TASK, "QA-2")] {
        store
            .register_task(NewTask {
                project_id: PROJECT,
                task_uuid,
                task_id,
                title: "Synthetic task",
                initial_status: InitialTaskStatus::Ready,
            })
            .await
            .unwrap();
    }
    store
        .register_event_source(NewEventSource {
            project_id: PROJECT,
            source_id: SOURCE,
            principal_id: PRINCIPAL,
            source_kind: EventSourceKind::Operator,
        })
        .await
        .unwrap();
    let binding = Binding {
        project_id: PROJECT.into(),
        source_id: SOURCE.into(),
        principal_id: PRINCIPAL.into(),
        task_uuids: vec![TASK.into(), OTHER_TASK.into()],
    };
    for (session, task, key) in [
        (SESSION, TASK, "create-bridge-session"),
        (OTHER_SESSION, OTHER_TASK, "create-other-session"),
    ] {
        reports::create(
            &mut store,
            &binding,
            key,
            &Create {
                session_id: session.into(),
                task_uuids: vec![task.into()],
                goal: "Exercise native bridge import".into(),
            },
        )
        .await
        .unwrap();
    }
    (store, binding)
}

async fn persisted_counts(db: &mut SqliteConnection) -> (i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM development_events),
                (SELECT count(*) FROM evidence),
                (SELECT count(*) FROM test_runs),
                (SELECT count(*) FROM agent_sessions)",
    )
    .fetch_one(db)
    .await
    .unwrap()
}

fn assert_public_projection(contents: &str) {
    for private in [
        PATH_MARKER,
        ARGV_MARKER,
        "repositoryPath",
        "worktreePorcelainRecords",
        "core.fsmonitor=false",
    ] {
        assert!(
            !contents.contains(private),
            "bridge projection leaked {private}"
        );
    }
}

#[tokio::test]
async fn imports_native_v01_with_attribution_and_replays_only_exact_bytes() {
    verify_native_import("sha1", 40).await;
}

#[tokio::test]
async fn seals_native_export_from_sha256_git_repository() {
    verify_native_import("sha256", 64).await;
}

async fn verify_native_import(object_format: &str, head_length: usize) {
    let export = native_export(object_format);
    assert_eq!(export.head.len(), head_length);
    let temp = tempfile::tempdir().unwrap();
    let db_path = temp.path().join("round.sqlite");
    let identity = StoreIdentity {
        app_identity: "vss.dashboard.development".into(),
        environment: Environment::Development,
        instance_id: "40000000-0000-4000-8000-000000000005".into(),
        data_generation: "50000000-0000-4000-8000-000000000005".into(),
    };
    let (mut store, binding) = initialize(&db_path, &identity).await;
    let mut db = SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&db_path))
        .await
        .unwrap();
    let before = persisted_counts(&mut db).await;
    assert_eq!(before, (2, 0, 0, 0));

    let mut wrong_task = export.document.clone();
    wrong_task["DevelopmentSession"]["taskId"] = json!("QA-2");
    wrong_task["DevelopmentReport"]["A"]["taskId"] = json!("QA-2");
    let mut wrong_version = export.document.clone();
    wrong_version["version"] = json!("0.2");
    let mut duplicate = br#"{"version":"0.1","#.to_vec();
    duplicate.extend_from_slice(&export.bytes[1..]);
    let nested_duplicate = std::str::from_utf8(&export.bytes)
        .unwrap()
        .replacen(r#""taskId""#, r#""taskId":"QA-1","taskId""#, 1)
        .into_bytes();
    for (scenario, session, raw) in [
        (
            "wrong task",
            SESSION,
            serde_json::to_vec(&wrong_task).unwrap(),
        ),
        ("wrong session", OTHER_SESSION, export.bytes.clone()),
        (
            "unsupported version",
            SESSION,
            serde_json::to_vec(&wrong_version).unwrap(),
        ),
        ("duplicate version", SESSION, duplicate),
        ("duplicate nested task ID", SESSION, nested_duplicate),
    ] {
        let result = reports::import_bridge(&mut store, &binding, session, &raw).await;
        assert!(
            matches!(
                result,
                Err(ReportError::Invalid | ReportError::Forbidden | ReportError::Unsupported)
            ),
            "{scenario}: {result:?}"
        );
        assert_eq!(persisted_counts(&mut db).await, before, "{scenario}");
    }

    let imported = reports::import_bridge(&mut store, &binding, SESSION, &export.bytes)
        .await
        .unwrap();
    let digest = Sha256::digest(&export.bytes);
    assert!(!imported.replayed);
    assert_eq!(imported.session_id, SESSION);
    assert_eq!(imported.package_hash, hex::encode(digest));
    assert_eq!(persisted_counts(&mut db).await, (before.0 + 1, 1, 0, 0));

    let evidence: (String, String, String, String, Vec<u8>, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT kind, source_id, principal_id, trust_level, content_hash, controlled_locator, command_arguments_json
         FROM evidence WHERE project_id = ? AND evidence_id = ?",
    )
    .bind(PROJECT)
    .bind(&imported.evidence_id)
    .fetch_one(&mut db)
    .await
    .unwrap();
    assert_eq!(
        evidence,
        (
            "bridge_v01".into(),
            SOURCE.into(),
            PRINCIPAL.into(),
            "external_declaration".into(),
            digest.to_vec(),
            None,
            None
        )
    );

    let (bridge_event_id, payload): (String, String) = sqlx::query_as(
        "SELECT event_id, payload_json FROM development_events
         WHERE project_id = ? AND development_session_id = ? AND event_type = 'project.updated'
           AND json_extract(payload_json, '$.action') = 'bridge_import'",
    )
    .bind(PROJECT)
    .bind(SESSION)
    .fetch_one(&mut db)
    .await
    .unwrap();
    assert_public_projection(&payload);
    let projection: Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(projection["schema"], SCHEMA);
    assert_eq!(projection["schema_version"], "0.1");
    assert_eq!(projection["mapping_version"], 1);
    assert_eq!(projection["package_hash"], imported.package_hash);
    assert_eq!(projection["task_uuid"], TASK);
    assert_eq!(projection["role_id"], "E02");
    assert_eq!(projection["snapshot_atomic"], false);
    assert_eq!(projection["changes"], export.document["FileChange"]);
    assert_eq!(projection["staged_paths"], json!([FILE]));
    assert_eq!(
        projection["git_command_count"],
        export.document["Evidence"].as_array().unwrap().len()
    );

    let finalized = reports::finalize(
        &mut store,
        &binding,
        SESSION,
        "finalize-bridge-session",
        &Finalize {
            expected_session_version: 0,
            summary: "Separate finalization declaration".into(),
            evidence_ids: vec![imported.evidence_id.clone()],
            revise: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(finalized.revision, Some(1));
    let sealed = reports::report(&mut store, PROJECT, SESSION, Some(1))
        .await
        .unwrap();
    assert_eq!(
        sealed
            .sections
            .iter()
            .map(|section| section.code.as_str())
            .collect::<Vec<_>>(),
        ["A", "B", "C", "D", "E", "F", "G"]
    );
    let source_id = format!("evidence:{}", imported.evidence_id);
    assert!(
        sealed
            .sources
            .iter()
            .any(|source| { source.id == source_id && source.kind == "bridge_v01" })
    );
    let event_id = format!("event:{bridge_event_id}");
    assert!(sealed.sources.iter().any(|source| source.id == event_id));
    assert!(sealed.sections[0].entries.iter().any(|entry| {
        entry.kind == EntryKind::Declaration
            && entry.text.contains(&imported.package_hash)
            && entry.source_ids.contains(&source_id)
            && entry.source_ids.contains(&event_id)
    }));
    let section_b = &sealed.sections[1];
    assert!(section_b.entries.iter().any(|entry| {
        entry.kind == EntryKind::Declaration
            && entry.text.contains(DECLARATION)
            && entry.source_ids.contains(&source_id)
    }));
    assert!(sealed.sections[2].entries.iter().any(|entry| {
        entry.kind == EntryKind::Declaration
            && entry.text.contains(&export.head)
            && entry.source_ids.contains(&source_id)
    }));
    assert!(
        sealed.sections[3]
            .entries
            .iter()
            .any(|entry| entry.kind == EntryKind::Gap)
    );
    assert!(
        sealed
            .sources
            .iter()
            .all(|source| !source.id.starts_with("agent-session:"))
    );

    let public = serde_json::to_string(&sealed).unwrap();
    assert_public_projection(&public);
    let task = store.task_state(PROJECT, TASK).await.unwrap().unwrap();
    assert_eq!((task.status.as_str(), task.row_version), ("ready", 0));
    let sealed_counts = persisted_counts(&mut db).await;
    let (_, evidence_count, test_count, agent_session_count) = sealed_counts;
    assert_eq!((evidence_count, test_count, agent_session_count), (1, 0, 0));

    store.close().await.unwrap();
    let mut store = RoundStore::open(&db_path, &identity).await.unwrap();
    let replay = reports::import_bridge(&mut store, &binding, SESSION, &export.bytes)
        .await
        .unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.session_id, imported.session_id);
    assert_eq!(replay.evidence_id, imported.evidence_id);
    assert_eq!(replay.package_hash, imported.package_hash);

    let mut changed_bytes = export.bytes.clone();
    changed_bytes.push(b' ');
    assert_eq!(
        serde_json::from_slice::<Value>(&changed_bytes).unwrap(),
        export.document
    );
    assert!(matches!(
        reports::import_bridge(&mut store, &binding, SESSION, &changed_bytes).await,
        Err(ReportError::Conflict)
    ));
    assert_eq!(persisted_counts(&mut db).await, sealed_counts);
    let reloaded = reports::report(&mut store, PROJECT, SESSION, Some(1))
        .await
        .unwrap();
    assert_eq!(serde_json::to_string(&reloaded).unwrap(), public);
    store.close().await.unwrap();
    db.close().await.unwrap();
}
