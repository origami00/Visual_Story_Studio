use super::super::command::{CommandAccess, CommandPrincipal, CommandService, CommandSource};
use super::*;
use rusqlite::types::Value as SqlValue;
use serde_json::json;

fn permit(_: CommandAccess<'_>) -> Option<CommandPrincipal> {
    Some(CommandPrincipal {
        id: "synthetic-user".into(),
        source: CommandSource::User,
    })
}

#[test]
fn documented_native_rename_example_matches_the_private_command_service() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../contracts/document-rename-v1.schema.json"
    ))
    .unwrap();
    let mut envelope = contract["examples"][0].clone();
    let expected_result = &contract["$defs"]["renameResult"]["examples"][0];
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(
            &new_operation_id().unwrap(),
            "native-contract",
            "Synthetic project",
        )
        .unwrap();
    seed_document(&host, &project);
    *envelope
        .get_mut("project_id")
        .expect("documented project ID") = json!(project.project_id);
    let request = serde_json::to_vec(&envelope).unwrap();
    let service = CommandService::new(&host, &project, permit);

    for (field, value) in [
        ("/payload/expected_revision", json!(1.0)),
        ("/payload/title", json!("   ")),
        ("/payload/title", json!("字".repeat(1366))),
    ] {
        let mut invalid = envelope.clone();
        *invalid.pointer_mut(field).expect("documented field") = value;
        assert_eq!(
            service
                .execute(&serde_json::to_vec(&invalid).unwrap())
                .unwrap_err()
                .code,
            ErrorCode::CommandInvalid,
            "{field} must pass the raw native checks"
        );
    }
    let missing = service.recover_receipt(&request).unwrap();
    assert_eq!(serde_json::to_string(&missing).unwrap(), "null");

    let first = service.execute(&request).unwrap();
    assert_eq!(
        &serde_json::from_str::<serde_json::Value>(&first.result_json).unwrap(),
        expected_result
    );
    assert_eq!(
        serde_json::to_value(&first).unwrap(),
        json!({
            "result_json": first.result_json,
            "result_schema_version": 1,
            "replayed": false,
        })
    );

    envelope["transport"] = json!({"retry_count": 1});
    let retry = serde_json::to_vec(&envelope).unwrap();
    let expected_replay = json!({
        "result_json": first.result_json,
        "result_schema_version": 1,
        "replayed": true,
    });
    let recovered = service.recover_receipt(&retry).unwrap();
    assert_eq!(serde_json::to_value(&recovered).unwrap(), expected_replay);
    let replayed = service.execute(&retry).unwrap();
    assert_eq!(serde_json::to_value(&replayed).unwrap(), expected_replay);

    let denied = CommandService::new(&host, &project, |_| None);
    let error = denied.recover_receipt(&retry).unwrap_err();
    assert_eq!(error.code, ErrorCode::CommandPermissionDenied);
    assert_eq!(error.code.as_str(), "COMMAND_PERMISSION_DENIED");
}

#[test]
fn summary_replays_the_sealed_result_after_reopening() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(&new_operation_id().unwrap(), "command-test", "Original")
        .unwrap();
    let envelope = json!({
        "schema_version": 1,
        "environment_id": "development",
        "project_id": project.project_id,
        "command_id": "read-summary",
        "command_type": "project.summary",
        "payload": {},
    });
    let request = serde_json::to_vec(&envelope).unwrap();

    let first = CommandService::new(&host, &project, permit)
        .execute(&request)
        .unwrap();
    let data: serde_json::Value = serde_json::from_str(&first.result_json).unwrap();
    assert_eq!(data["name"], "Original");
    assert_eq!(first.result_schema_version, 1);
    assert!(!first.replayed);

    host.test_write_display_name(&project.registration_id, project.generation, "Changed")
        .unwrap();
    drop(host);
    let reopened = fixture.host();
    let again = CommandService::new(&reopened, &project, permit)
        .execute(&request)
        .unwrap();
    assert!(again.replayed);
    assert_eq!(again.result_json, first.result_json);
    assert_eq!(again.result_schema_version, first.result_schema_version);
    assert_eq!(
        reopened
            .read_project(&project.registration_id, project.generation)
            .unwrap()
            .name,
        "Changed"
    );
}

#[test]
fn inline_receipt_survives_database_restore_while_package_capture_is_rejected() {
    assert_inline_receipt_survives_database_restore(None);
}

#[test]
fn rename_receipt_survives_database_restore_with_the_primary_edit_operation() {
    assert_inline_receipt_survives_database_restore(Some("Recovered title"));
}

fn receipt_row(db: &rusqlite::Connection) -> Vec<SqlValue> {
    let mut statement = db
        .prepare(
            "SELECT environment_id, project_id, command_id, session_id, command_type,
                        request_hash, result_json, result_schema_version, transaction_id,
                        operation_group_id, operation_id, completed_at FROM command_receipts",
        )
        .unwrap();
    let columns = statement.column_count();
    let mut rows = statement.query([]).unwrap();
    let row = rows.next().unwrap().expect("one command receipt");
    let fields = (0..columns)
        .map(|column| row.get(column).unwrap())
        .collect();
    assert!(
        rows.next().unwrap().is_none(),
        "only one receipt is present"
    );
    fields
}

fn assert_inline_receipt_survives_database_restore(rename_title: Option<&str>) {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(
            &new_operation_id().unwrap(),
            "command-receipt-source",
            "Synthetic project",
        )
        .unwrap();
    let envelope = if let Some(title) = rename_title {
        seed_document(&host, &project);
        rename_request(
            Environment::Development,
            &project,
            "rename-before-backup",
            1,
            title,
        )
    } else {
        json!({
            "schema_version": 1,
            "environment_id": "development",
            "project_id": project.project_id,
            "command_id": "summary-before-backup",
            "command_type": "project.summary",
            "payload": {},
        })
    };
    let request = serde_json::to_vec(&envelope).unwrap();
    let reply = CommandService::new(&host, &project, permit)
        .execute(&request)
        .unwrap();
    assert!(!reply.replayed);
    let mut canonical_request = envelope;
    canonical_request["actor"] = json!({"id": "synthetic-user", "source": "user"});
    let request_hash = crate::lineage::sha256(&serde_jcs::to_vec(&canonical_request).unwrap());

    let source = fixture.packages().join("command-receipt-source");
    let source_db = source.join(DATABASE);
    let registry_db = fixture.projects().join(REGISTRY);
    let originals = [
        source_db.clone(),
        source.join(DESCRIPTOR),
        source.join(PROJECT_LOCK),
        registry_db.clone(),
        fixture.projects().join(REGISTRY_LOCK),
    ]
    .map(|path| {
        let bytes = fs::read(&path).unwrap();
        (path, bytes)
    });
    native_files::require_no_sidecars(&source_db).unwrap();
    native_files::require_no_sidecars(&registry_db).unwrap();
    let original_binding = Registry::open(&host)
        .unwrap()
        .binding(&project.registration_id)
        .unwrap();

    let capture_id = new_operation_id().unwrap();
    let denied = host
        .capture_project(&capture_id, &project.registration_id, project.generation)
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::DatabaseIdentityMismatch);
    assert!(
        denied
            .detail
            .contains("cannot prove absence of external references"),
        "{denied:?}"
    );
    assert!(host.recover_capture(&capture_id, false).is_err());
    for prefix in [".capture-stage-", "capture-"] {
        assert!(
            native_files::absent(&fixture.projects().join(format!("{prefix}{capture_id}")))
                .unwrap()
        );
    }

    // The database pair and restored file stay outside the registered package.
    let scratch = Builder::new()
        .prefix("command-receipt-recovery-")
        .tempdir_in(fixture.scope.path())
        .unwrap();
    let scratch_root = crate::paths::canonical_plain(scratch.path(), true).unwrap();
    let pair_root = scratch_root.join("database-pair");
    fs::create_dir(&pair_root).unwrap();
    let scratch_context = host.project_context(&original_binding.descriptor, &pair_root);
    let (backup, original_receipt) = {
        let registry = Registry::open(&host).unwrap();
        let binding = registry
            .binding_at(&project.registration_id, project.generation)
            .unwrap();
        let bound = host.verified_bound(&registry, &binding).unwrap();
        let db = bound.connection(true).unwrap();
        let receipt = receipt_row(&db);
        assert_eq!(receipt[5], SqlValue::Text(request_hash));
        assert_eq!(receipt[6], SqlValue::Text(reply.result_json));
        assert_eq!(receipt[7], SqlValue::Integer(reply.result_schema_version));
        if let Some(title) = rename_title {
            assert_rename_recovery_state(&db, title);
        } else {
            for field in [3, 9, 10] {
                assert_eq!(receipt[field], SqlValue::Null);
            }
        }
        let backup = crate::backup::create(&pair_root, &db, &scratch_context, SCHEMA).unwrap();
        (backup, receipt)
    };
    let offline = scratch_root.join("restored.sqlite3");
    let restored = crate::RestoreService
        .restore(&scratch_context, &backup, &offline)
        .unwrap();
    assert_eq!(restored, offline);
    let db = crate::connect(&restored, true).unwrap();
    assert_eq!(receipt_row(&db), original_receipt);
    if let Some(title) = rename_title {
        assert_rename_recovery_state(&db, title);
    }
    assert_eq!(
        crate::checks::verify(&db, &scratch_context, SCHEMA)
            .unwrap()
            .version,
        SCHEMA
    );
    db.close().unwrap();
    native_files::require_no_sidecars(&restored).unwrap();

    let registry = Registry::open(&host).unwrap();
    assert_eq!(
        registry.binding(&project.registration_id).unwrap(),
        original_binding
    );
    drop(registry);
    for (path, bytes) in originals {
        assert_eq!(fs::read(&path).unwrap(), bytes, "changed {path:?}");
    }
    native_files::require_no_sidecars(&source_db).unwrap();
    native_files::require_no_sidecars(&registry_db).unwrap();
}

fn assert_rename_recovery_state(db: &rusqlite::Connection, title: &str) {
    let (document_title, revision, sequence, forward, inverse, source, result_json) = db
        .query_row(
            "SELECT d.title, d.revision, o.sequence_no, o.operation_data_json,
                    o.inverse_data_json, o.source, r.result_json
               FROM command_receipts r
               JOIN edit_operations o ON o.id = r.operation_id
                AND o.environment_id = r.environment_id
                AND o.project_id = r.project_id
                AND o.command_id = r.command_id
                AND o.session_id = r.session_id
                AND o.transaction_id = r.transaction_id
                AND o.operation_group_id = r.operation_group_id
                AND o.operation_type = r.command_type
               JOIN documents d ON d.id = o.target_id
              WHERE r.command_type = 'document.rename'
                AND r.session_id = 'editor' AND o.target_type = 'document' AND d.id = 'doc'",
            [],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                ))
            },
        )
        .expect("the rename receipt must match its primary edit operation and document");
    assert_eq!(document_title, title);
    assert_eq!(revision, 2);
    assert_eq!(sequence, 1);
    assert_eq!(forward, json!({"title": title}).to_string());
    assert_eq!(inverse, json!({"title": "Old title"}).to_string());
    assert_eq!(source, "user");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&result_json).unwrap(),
        json!({"document_id": "doc", "title": title, "revision": revision})
    );
}

fn seed_document(host: &WindowsProjectHost, project: &ActivationReceipt) {
    host.test_d09_batch(&project.registration_id, project.generation, |tx| {
        tx.execute(
            "INSERT INTO works (id, project_id, name, created_at, updated_at)
             VALUES ('work', ?1, 'Synthetic work', 1, 1)",
            [&project.project_id],
        )
        .code(SQL)?;
        tx.execute(
            "INSERT INTO documents (id, work_id, title, created_at, updated_at)
             VALUES ('doc', 'work', 'Old title', 1, 1)",
            [],
        )
        .code(SQL)?;
        tx.execute(
            "INSERT INTO edit_sessions (id, environment_id, project_id, editor_type, document_id,
                started_at, last_activity_at)
             VALUES ('editor', ?1, ?2, 'novel', 'doc', 1, 1)",
            rusqlite::params![host.application.environment.id(), project.project_id],
        )
        .code(SQL)?;
        Ok(())
    })
    .unwrap();
}

fn rename_request(
    environment: Environment,
    project: &ActivationReceipt,
    id: &str,
    revision: i64,
    title: &str,
) -> serde_json::Value {
    json!({
        "schema_version": 1,
        "environment_id": environment.id(),
        "project_id": project.project_id,
        "command_id": id,
        "command_type": "document.rename",
        "payload": { "document_id": "doc", "session_id": "editor", "expected_revision": revision, "title": title },
    })
}

#[test]
fn inline_rename_package_restores_offline_then_activates_with_its_sealed_receipt() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize().with_inline_rename_recovery().unwrap();
    let source = host
        .new_project(
            &new_operation_id().unwrap(),
            "command-package",
            "Synthetic project",
        )
        .unwrap();
    seed_document(&host, &source);
    let title = "Chapter / 春";
    let request = serde_json::to_vec(&rename_request(
        Environment::Development,
        &source,
        "rename-before-capture",
        1,
        title,
    ))
    .unwrap();
    let reply = CommandService::new(&host, &source, permit)
        .execute(&request)
        .unwrap();
    let before = host
        .run_bound_read(&source.registration_id, source.generation, |db, _| {
            assert_rename_recovery_state(db, title);
            Ok(receipt_row(db))
        })
        .unwrap();
    let id = &source.registration_id;
    let previous = Registry::open(&host).unwrap().binding(id).unwrap();
    let captured = host
        .capture_project(&new_operation_id().unwrap(), id, source.generation)
        .unwrap();
    assert_eq!(captured.captured_generation, source.generation);

    // After the verified capture, even an old source with sidecars must be left alone.
    let source_root = fixture.packages().join("command-package");
    let database = source_root.join(DATABASE);
    let mut source_files = vec![
        database.clone(),
        source_root.join(DESCRIPTOR),
        source_root.join(PROJECT_LOCK),
    ];
    for suffix in ["-journal", "-wal", "-shm"] {
        let path = database.with_file_name(format!("project.sqlite3{suffix}"));
        fs::write(&path, suffix.as_bytes()).unwrap();
        source_files.push(path);
    }
    let originals: Vec<_> = source_files
        .into_iter()
        .map(|path| {
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect();
    drop(host);
    let host = fixture.host().with_inline_rename_recovery().unwrap();
    let offline = host
        .restore_offline(
            &new_operation_id().unwrap(),
            id,
            &captured.capture_id,
            source.generation,
            &fixture.packages(),
            "command-recovered",
        )
        .unwrap();
    drop(host);
    let host = fixture.host().with_inline_rename_recovery().unwrap();
    let OfflineRecovery::Ready(recorded) = host
        .recover_offline_restore(&offline.operation_id, false)
        .unwrap()
    else {
        panic!("reopened host did not recover the published offline package");
    };
    assert_eq!(*recorded, offline);
    let offline = *recorded;
    assert_eq!(
        Registry::open(&host).unwrap().binding(id).unwrap(),
        previous
    );
    assert_eq!(offline.captured_generation, source.generation);
    assert_eq!(offline.expected_active_generation, source.generation);
    assert_eq!(offline.target_generation, source.generation + 1);
    assert!(
        host.recover_restore_activation(&offline.activation_operation_id)
            .unwrap()
            .is_none()
    );
    assert!(host.read_project(id, offline.target_generation).is_err());
    let recovered_database = offline.final_root.join(DATABASE);
    let db = crate::connect(&recovered_database, true).unwrap();
    assert_eq!(receipt_row(&db), before);
    assert_rename_recovery_state(&db, title);
    db.close().unwrap();
    native_files::require_no_sidecars(&recovered_database).unwrap();

    let activated = host
        .activate_restored_project(&offline, source.generation)
        .unwrap();
    assert_eq!(activated.registration_id, source.registration_id);
    assert_eq!(activated.project_id, source.project_id);
    assert_eq!(activated.generation, offline.target_generation);
    let binding = Registry::open(&host).unwrap().binding(id).unwrap();
    assert_eq!(binding.descriptor.generation, activated.generation);
    assert_eq!(binding.root_path, offline.final_root);
    let replay = CommandService::new(&host, &activated, permit)
        .execute(&request)
        .unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.result_json, reply.result_json);
    assert_eq!(replay.result_schema_version, reply.result_schema_version);
    host.run_bound_read(id, activated.generation, |db, _| {
        assert_eq!(receipt_row(db), before);
        assert_rename_recovery_state(db, title);
        Ok(())
    })
    .unwrap();
    assert!(host.validate_write_batch(id, source.generation).is_err());
    for (path, bytes) in originals {
        assert_eq!(fs::read(&path).unwrap(), bytes, "changed original {path:?}");
    }
}

#[test]
fn inline_rename_package_rejects_unrecognized_history_and_preserves_move_policy() {
    let fixture = Fixture::new(Environment::Staging);
    let host = fixture.initialize().with_inline_rename_recovery().unwrap();
    let source = host
        .new_project(&new_operation_id().unwrap(), "source", "Project")
        .unwrap();
    seed_document(&host, &source);
    let id = &source.registration_id;
    // The old document title is persisted data, independent of the new-title input rules.
    host.test_d09_batch(id, source.generation, |tx| {
        tx.execute_batch(
            "UPDATE documents SET title='' WHERE id='doc';
             UPDATE edit_sessions SET editor_type='screenplay', lease_token='fixture-lease',
                    lease_expires_at=9223372036854775807 WHERE id='editor';",
        )
        .code(SQL)
    })
    .unwrap();
    let request = serde_json::to_vec(&rename_request(
        Environment::Staging,
        &source,
        "rename",
        1,
        "New",
    ))
    .unwrap();
    CommandService::new(&host, &source, permit)
        .execute(&request)
        .unwrap();
    host.capture_project(&new_operation_id().unwrap(), id, source.generation)
        .unwrap();
    assert!(
        host.move_project(
            &new_operation_id().unwrap(),
            id,
            source.generation,
            &fixture.packages(),
            "moved"
        )
        .unwrap_err()
        .detail
        .contains("cannot prove absence of external references")
    );
    let try_capture = || {
        let capture_id = new_operation_id().unwrap();
        let failure = host
            .capture_project(&capture_id, id, source.generation)
            .unwrap_err();
        assert_eq!(failure.code, ErrorCode::DatabaseIdentityMismatch);
        assert!(
            failure.detail.contains("inline document.rename"),
            "{failure:?}"
        );
        assert!(host.recover_capture(&capture_id, false).is_err());
        for prefix in [".capture-stage-", "capture-"] {
            let path = fixture.projects().join(format!("{prefix}{capture_id}"));
            assert!(
                native_files::absent(&path).unwrap(),
                "unexpected capture path {path:?}"
            );
        }
    };
    for invalid in [
        r#"{"title":"Old title","asset_ref":"assets/file"}"#,
        r#"{"title":"Old title","title":"duplicate"}"#,
        r#"["Old title"]"#,
    ] {
        host.test_d09_batch(id, source.generation, |tx| {
            tx.execute("UPDATE edit_operations SET inverse_data_json=?1", [invalid])
                .code(SQL)?;
            Ok(())
        })
        .unwrap();
        try_capture();
    }
    host.test_d09_batch(id, source.generation, |tx| {
        tx.execute(
            "UPDATE edit_operations SET inverse_data_json=?1",
            [r#"{"title":""}"#],
        )
        .code(SQL)?;
        tx.execute(
            "UPDATE edit_sessions SET metadata_json=?1",
            [r#"{"payload_ref":"outside"}"#],
        )
        .code(SQL)?;
        Ok(())
    })
    .unwrap();
    try_capture();
    host.test_d09_batch(id, source.generation, |tx| {
        tx.execute("UPDATE edit_sessions SET metadata_json='{}'", [])
            .code(SQL)?;
        tx.execute(
            "UPDATE documents SET title='contradictory title' WHERE id='doc'",
            [],
        )
        .code(SQL)?;
        Ok(())
    })
    .unwrap();
    try_capture();
    host.test_d09_batch(id, source.generation, |tx| {
        tx.execute("UPDATE documents SET title='New' WHERE id='doc'", [])
            .code(SQL)?;
        Ok(())
    })
    .unwrap();
    let other = json!({"schema_version":1, "environment_id":"staging","project_id":source.project_id,
                       "command_id":"unknown-to-rename-inventory","command_type":"project.summary","payload":{}});
    CommandService::new(&host, &source, permit)
        .execute(&serde_json::to_vec(&other).unwrap())
        .unwrap();
    try_capture();
    assert_eq!(
        Registry::open(&host)
            .unwrap()
            .binding(id)
            .unwrap()
            .descriptor
            .generation,
        source.generation
    );
}

#[test]
fn rename_replays_even_after_the_edit_session_closes() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(&new_operation_id().unwrap(), "renames", "Synthetic project")
        .unwrap();
    seed_document(&host, &project);
    let mut request = rename_request(Environment::Development, &project, "rename", 1, "New title");
    let service = CommandService::new(&host, &project, permit);

    let first = service
        .execute(&serde_json::to_vec(&request).unwrap())
        .unwrap();
    let data: serde_json::Value = serde_json::from_str(&first.result_json).unwrap();
    assert_eq!(
        data,
        json!({"document_id": "doc", "title": "New title", "revision": 2})
    );
    assert!(!first.replayed);
    host.test_d09_batch(&project.registration_id, project.generation, |tx| {
        tx.execute(
            "UPDATE edit_sessions SET status='closed', closed_at=2 WHERE id='editor'",
            [],
        )
        .code(SQL)?;
        Ok(())
    })
    .unwrap();

    let again = service
        .execute(&serde_json::to_vec(&request).unwrap())
        .unwrap();
    assert!(again.replayed);
    assert_eq!(again.result_json, first.result_json);
    request["command_id"] = json!("new-rename");
    let refused = service
        .execute(&serde_json::to_vec(&request).unwrap())
        .unwrap_err();
    assert_eq!(refused.code.as_str(), "SESSION_NOT_OPEN");
}

#[test]
fn recovery_miss_does_not_execute_and_hit_returns_the_sealed_result() {
    let fixture = Fixture::new(Environment::Staging);
    let host = fixture.initialize();
    let project = host
        .new_project(&new_operation_id().unwrap(), "recover", "Synthetic project")
        .unwrap();
    seed_document(&host, &project);
    let request = serde_json::to_vec(&rename_request(
        Environment::Staging,
        &project,
        "recover-rename",
        1,
        "New title",
    ))
    .unwrap();
    let service = CommandService::new(&host, &project, permit);
    assert_eq!(service.recover_receipt(&request).unwrap(), None);

    // The first execute still sees the old revision and applies the rename.
    let first = service.execute(&request).unwrap();
    assert!(!first.replayed);
    drop(host);
    let reopened = fixture.host();
    let restored = CommandService::new(&reopened, &project, permit)
        .recover_receipt(&request)
        .unwrap()
        .unwrap();
    assert!(restored.replayed);
    assert_eq!(restored.result_json, first.result_json);
    assert_eq!(restored.result_schema_version, first.result_schema_version);
}

fn document_state(
    host: &WindowsProjectHost,
    project: &ActivationReceipt,
) -> (String, i64, i64, i64) {
    host.run_bound_read(&project.registration_id, project.generation, |db, _| {
        db.query_row(
            "SELECT title,revision,(SELECT count(*) FROM command_receipts),
                (SELECT count(*) FROM edit_operations) FROM documents WHERE id='doc'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .code(SQL)
    })
    .unwrap()
}

#[test]
fn canonical_request_ignores_transport_and_preserves_the_business_payload() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(
            &new_operation_id().unwrap(),
            "canonical",
            "Synthetic project",
        )
        .unwrap();
    seed_document(&host, &project);
    let service = CommandService::new(&host, &project, permit);
    let mut request = rename_request(Environment::Development, &project, "canonical", 1, "潮汐");
    let first = service
        .execute(&serde_json::to_vec(&request).unwrap())
        .unwrap();

    let reordered = format!(
        r#"{{"transport":{{"retry_count":7,"timestamp_ms":9007199254740993}},
          "payload":{{"title":"\u6f6e\u6c50","session_id":"editor","expected_revision":1,"document_id":"doc"}},
          "command_type":"document.rename","command_id":"canonical","project_id":"{}","environment_id":"development","schema_version":1}}"#,
        project.project_id
    );
    let replay = service.execute(reordered.as_bytes()).unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.result_json, first.result_json);

    let expected = format!(
        r#"{{"actor":{{"id":"synthetic-user","source":"user"}},"command_id":"canonical","command_type":"document.rename","environment_id":"development","payload":{{"document_id":"doc","expected_revision":1,"session_id":"editor","title":"潮汐"}},"project_id":"{}","schema_version":1}}"#,
        project.project_id
    );
    let digest = host
        .run_bound_read(&project.registration_id, project.generation, |db, _| {
            db.query_row(
                "SELECT request_hash FROM command_receipts WHERE command_id='canonical'",
                [],
                |row| row.get::<_, String>(0),
            )
            .code(SQL)
        })
        .unwrap();
    assert_eq!(digest, crate::lineage::sha256(expected.as_bytes()));

    request["payload"]["title"] = json!("変更");
    assert_eq!(
        service
            .execute(&serde_json::to_vec(&request).unwrap())
            .unwrap_err()
            .code,
        ErrorCode::IdempotencyKeyReused
    );
    assert_eq!(document_state(&host, &project), ("潮汐".into(), 2, 1, 1));
}

#[test]
fn duplicate_members_and_forged_principals_are_rejected_before_authorization() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(
            &new_operation_id().unwrap(),
            "invalid-input",
            "Synthetic project",
        )
        .unwrap();
    seed_document(&host, &project);
    let called = std::cell::Cell::new(0);
    let service = CommandService::new(&host, &project, |access: CommandAccess<'_>| {
        called.set(called.get() + 1);
        permit(access)
    });
    let request = rename_request(
        Environment::Development,
        &project,
        "untrusted",
        1,
        "New title",
    )
    .to_string();
    let inputs = [
        request.replacen(
            r#""command_id":"untrusted""#,
            r#""command_id":"untrusted","command\u005fid":"untrusted""#,
            1,
        ),
        request.replacen(
            r#""title":"New title""#,
            r#""title":"Other title","\u0074itle":"New title""#,
            1,
        ),
        request.replacen(
            r#""expected_revision":1"#,
            r#""expected_revision":9007199254740992"#,
            1,
        ),
        request.replacen(
            '{',
            r#"{"actor":{"source":"user","id":"synthetic-user"},"#,
            1,
        ),
        request.replacen('{', r#"{"transport":{"retry_count":1,"retry_count":2},"#, 1),
    ];
    for input in inputs {
        assert_ne!(input, request);
        assert_eq!(
            service.execute(input.as_bytes()).unwrap_err().code,
            ErrorCode::CommandInvalid
        );
    }
    assert_eq!(called.get(), 0);
    assert_eq!(
        document_state(&host, &project),
        ("Old title".into(), 1, 0, 0)
    );
}

#[test]
fn revocation_blocks_receipt_replay_and_recovery() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(
            &new_operation_id().unwrap(),
            "revocation",
            "Synthetic project",
        )
        .unwrap();
    seed_document(&host, &project);
    let active = std::cell::Cell::new(true);
    let service = CommandService::new(&host, &project, |access: CommandAccess<'_>| {
        assert_eq!(access.environment, Environment::Development);
        assert_eq!(access.project_id, project.project_id);
        assert_eq!(access.registration_id, project.registration_id);
        assert_eq!(access.generation, project.generation);
        assert_eq!(access.command_id, "permission");
        assert_eq!(
            access.target,
            super::super::command::CommandTarget::RenameDocument {
                document_id: "doc",
                session_id: "editor",
                expected_revision: 1,
                title: "Authorized",
            }
        );
        if active.get() { permit(access) } else { None }
    });
    let request = serde_json::to_vec(&rename_request(
        Environment::Development,
        &project,
        "permission",
        1,
        "Authorized",
    ))
    .unwrap();
    let first = service.execute(&request).unwrap();
    assert!(!first.replayed);
    active.set(false);
    assert_eq!(
        service.execute(&request).unwrap_err().code,
        ErrorCode::CommandPermissionDenied
    );
    assert_eq!(
        service.recover_receipt(&request).unwrap_err().code,
        ErrorCode::CommandPermissionDenied
    );

    let another = CommandService::new(&host, &project, |_access: CommandAccess<'_>| {
        Some(CommandPrincipal {
            id: "another-authorized-user".into(),
            source: CommandSource::User,
        })
    });
    assert_eq!(
        another.recover_receipt(&request).unwrap_err().code,
        ErrorCode::IdempotencyKeyReused
    );
    assert_eq!(
        document_state(&host, &project),
        ("Authorized".into(), 2, 1, 1)
    );
}

#[test]
fn scope_and_revision_rejections_leave_the_command_key_unused() {
    let fixture = Fixture::new(Environment::Staging);
    let host = fixture.initialize();
    let project = host
        .new_project(&new_operation_id().unwrap(), "scope", "Synthetic project")
        .unwrap();
    seed_document(&host, &project);
    let service = CommandService::new(&host, &project, permit);
    let mut request = rename_request(Environment::Development, &project, "edit", 99, "Verified");
    let failure = service
        .execute(&serde_json::to_vec(&request).unwrap())
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::EnvironmentMismatch);

    request["environment_id"] = json!("staging");
    request["project_id"] = json!(new_operation_id().unwrap());
    let failure = service
        .execute(&serde_json::to_vec(&request).unwrap())
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::TargetScopeMismatch);

    request["project_id"] = json!(project.project_id);
    let stale = serde_json::to_vec(&request).unwrap();
    assert_eq!(
        service.execute(&stale).unwrap_err().code,
        ErrorCode::RevisionConflict
    );
    assert_eq!(service.recover_receipt(&stale).unwrap(), None);

    request["payload"]["expected_revision"] = json!(1);
    request["payload"]["document_id"] = json!("other-document");
    let failure = service
        .execute(&serde_json::to_vec(&request).unwrap())
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::TargetScopeMismatch);
    assert_eq!(
        document_state(&host, &project),
        ("Old title".into(), 1, 0, 0)
    );

    request["payload"]["document_id"] = json!("doc");
    assert!(
        !service
            .execute(&serde_json::to_vec(&request).unwrap())
            .unwrap()
            .replayed
    );
    assert_eq!(
        document_state(&host, &project),
        ("Verified".into(), 2, 1, 1)
    );
}

#[test]
fn edit_log_failure_rolls_back_the_receipt_and_the_title() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(
            &new_operation_id().unwrap(),
            "rollback",
            "Synthetic project",
        )
        .unwrap();
    seed_document(&host, &project);
    super::super::command::EDIT_OPERATION_FAULT.with(|fault| {
        fault.set(Some(
            super::super::command::EditOperationFault::RejectInsert,
        ))
    });

    let request = serde_json::to_vec(&rename_request(
        Environment::Development,
        &project,
        "fail-log",
        1,
        "New title",
    ))
    .unwrap();
    let service = CommandService::new(&host, &project, permit);
    let failed = service.execute(&request).unwrap_err();
    assert_eq!(failed.code, ErrorCode::MigrationSqlFailed);
    assert!(failed.detail.contains("synthetic edit log failure"));
    assert_eq!(service.recover_receipt(&request).unwrap(), None);
    assert_eq!(
        document_state(&host, &project),
        ("Old title".into(), 1, 0, 0)
    );
}

#[test]
fn lost_reply_after_commit_can_be_resolved_after_process_exit() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(
            &new_operation_id().unwrap(),
            "lost-reply",
            "Synthetic project",
        )
        .unwrap();
    seed_document(&host, &project);
    drop(host);

    let status = fixture.child("command-committed", &project.operation_id);
    assert_eq!(status.code(), Some(93));

    let reopened = fixture.host();
    let request = serde_json::to_vec(&rename_request(
        Environment::Development,
        &project,
        "lost-ack",
        1,
        "Committed",
    ))
    .unwrap();
    let service = CommandService::new(&reopened, &project, permit);
    let recovered = service.recover_receipt(&request).unwrap().unwrap();
    assert!(recovered.replayed);
    assert_eq!(service.execute(&request).unwrap(), recovered);
    assert_eq!(
        document_state(&reopened, &project),
        ("Committed".into(), 2, 1, 1)
    );
}

pub(super) fn run_child(host: &WindowsProjectHost, operation_id: &str) {
    let NewRecovery::Committed(project) = host.recover_new(operation_id, false).unwrap() else {
        panic!("fixture project was not committed");
    };
    let request = serde_json::to_vec(&rename_request(
        host.application.environment,
        &project,
        "lost-ack",
        1,
        "Committed",
    ))
    .unwrap();
    let result = CommandService::new(host, &project, permit)
        .execute(&request)
        .unwrap();
    panic!("fixture should have exited after commit before returning {result:?}");
}

#[test]
fn competing_process_gets_busy_then_the_same_key_replays_on_retry() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(
            &new_operation_id().unwrap(),
            "competing",
            "Synthetic project",
        )
        .unwrap();
    seed_document(&host, &project);
    let request = serde_json::to_vec(&rename_request(
        Environment::Development,
        &project,
        "same-command",
        1,
        "Once",
    ))
    .unwrap();
    let service = CommandService::new(&host, &project, |access: CommandAccess<'_>| {
        let status = fixture
            .child_command("command-busy", &project.operation_id)
            .env("VSS_D3_COMMAND_PROJECT_ID", &project.project_id)
            .env("VSS_D3_COMMAND_REGISTRATION_ID", &project.registration_id)
            .status()
            .unwrap();
        assert!(status.success());
        permit(access)
    });

    let first = service.execute(&request).unwrap();
    assert!(!first.replayed);
    let retry = CommandService::new(&host, &project, permit)
        .execute(&request)
        .unwrap();
    assert!(retry.replayed);
    assert_eq!(retry.result_json, first.result_json);
    assert_eq!(document_state(&host, &project), ("Once".into(), 2, 1, 1));
}

pub(super) fn run_busy_child(host: &WindowsProjectHost, operation_id: &str) {
    let project = ActivationReceipt {
        operation_id: operation_id.into(),
        project_id: env::var("VSS_D3_COMMAND_PROJECT_ID").unwrap(),
        registration_id: env::var("VSS_D3_COMMAND_REGISTRATION_ID").unwrap(),
        generation: 1,
    };
    let request = serde_json::to_vec(&rename_request(
        host.application.environment,
        &project,
        "same-command",
        1,
        "Once",
    ))
    .unwrap();
    let service = CommandService::new(host, &project, permit);
    assert_eq!(
        service.execute(&request).unwrap_err().code,
        ErrorCode::ProjectBusy
    );
}

#[test]
fn an_old_registration_cannot_recover_a_receipt_at_the_new_generation() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let original = host
        .new_project(
            &new_operation_id().unwrap(),
            "before-move",
            "Synthetic project",
        )
        .unwrap();
    let current = host
        .move_project(
            &new_operation_id().unwrap(),
            &original.registration_id,
            original.generation,
            &fixture.packages(),
            "after-move",
        )
        .unwrap();
    assert!(current.generation > original.generation);
    let request = json!({
        "schema_version": 1,
        "environment_id": "development",
        "project_id": current.project_id,
        "command_id": "current-generation",
        "command_type": "project.summary",
        "payload": {},
    })
    .to_string();
    let service = CommandService::new(&host, &current, permit);
    assert!(!service.execute(request.as_bytes()).unwrap().replayed);

    let stale = CommandService::new(&host, &original, |_scope: CommandAccess<'_>| {
        panic!("an old registration must not reach the authorization policy");
    });
    assert_eq!(
        stale.recover_receipt(request.as_bytes()).unwrap_err().code,
        ErrorCode::DatabaseIdentityMismatch
    );
    assert!(
        service
            .recover_receipt(request.as_bytes())
            .unwrap()
            .is_some()
    );
}

#[test]
fn codex_writes_and_production_commands_are_rejected() {
    let production = Fixture::new(Environment::Production);
    let host = production.initialize();
    let project = host
        .new_project(
            &new_operation_id().unwrap(),
            "prod-fixture",
            "Synthetic project",
        )
        .unwrap();
    let request = json!({
        "schema_version": 1,
        "environment_id": "production",
        "project_id": project.project_id,
        "command_id": "production-summary",
        "command_type": "project.summary",
        "payload": {},
    })
    .to_string();
    let command = CommandService::new(&host, &project, |_scope: CommandAccess<'_>| {
        panic!("production command must be refused before authorization");
    });
    assert_eq!(
        command.execute(request.as_bytes()).unwrap_err().code,
        ErrorCode::CommandPermissionDenied
    );
    assert_eq!(
        command
            .recover_receipt(request.as_bytes())
            .unwrap_err()
            .code,
        ErrorCode::CommandPermissionDenied
    );
    assert!(host.with_inline_rename_recovery().is_err());
    drop(production);

    let development = Fixture::new(Environment::Development);
    let host = development.initialize();
    let project = host
        .new_project(
            &new_operation_id().unwrap(),
            "codex-fixture",
            "Synthetic project",
        )
        .unwrap();
    seed_document(&host, &project);
    let command = CommandService::new(&host, &project, |_scope: CommandAccess<'_>| {
        Some(CommandPrincipal {
            id: "synthetic-codex".into(),
            source: CommandSource::Codex,
        })
    });
    let rename =
        rename_request(Environment::Development, &project, "write", 1, "Codex edit").to_string();
    assert_eq!(
        command.execute(rename.as_bytes()).unwrap_err().code,
        ErrorCode::CommandPermissionDenied
    );
    assert_eq!(
        document_state(&host, &project),
        ("Old title".into(), 1, 0, 0)
    );
    let read = json!({
        "schema_version": 1,
        "environment_id": "development",
        "project_id": project.project_id,
        "command_id": "codex-summary",
        "command_type": "project.summary",
        "payload": {},
    })
    .to_string();
    assert!(!command.execute(read.as_bytes()).unwrap().replayed);
    assert_eq!(
        document_state(&host, &project),
        ("Old title".into(), 1, 1, 0)
    );
}

#[test]
fn expired_edit_lease_cannot_create_a_receipt() {
    let fixture = Fixture::new(Environment::Staging);
    let host = fixture.initialize();
    let project = host
        .new_project(&new_operation_id().unwrap(), "lease", "Synthetic project")
        .unwrap();
    seed_document(&host, &project);
    host.test_d09_batch(&project.registration_id, project.generation, |tx| {
        tx.execute(
            "UPDATE edit_sessions SET lease_token = 'synthetic-lease', lease_expires_at = 1",
            [],
        )
        .code(SQL)?;
        Ok(())
    })
    .unwrap();
    let request = rename_request(Environment::Staging, &project, "expired", 1, "Later").to_string();
    let command = CommandService::new(&host, &project, permit);
    assert_eq!(
        command.execute(request.as_bytes()).unwrap_err().code,
        ErrorCode::SessionNotOpen
    );
    assert_eq!(command.recover_receipt(request.as_bytes()).unwrap(), None);
    assert_eq!(
        document_state(&host, &project),
        ("Old title".into(), 1, 0, 0)
    );
}

#[test]
fn repeated_edits_preserve_session_sequence_and_the_inverse_titles_through_package_recovery() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(&new_operation_id().unwrap(), "ordered", "Synthetic project")
        .unwrap();
    seed_document(&host, &project);
    let service = CommandService::new(&host, &project, permit);
    let first = rename_request(
        Environment::Development,
        &project,
        "z-first-edit",
        1,
        "First title",
    )
    .to_string();
    let second = rename_request(
        Environment::Development,
        &project,
        "a-second-edit",
        2,
        "Second title",
    )
    .to_string();
    let first_reply = service.execute(first.as_bytes()).unwrap();
    let second_reply = service.execute(second.as_bytes()).unwrap();
    let expected = [
        ("z-first-edit", 1, "Old title", "First title", &first_reply),
        (
            "a-second-edit",
            2,
            "First title",
            "Second title",
            &second_reply,
        ),
    ];
    for (_, sequence, _, title, reply) in expected {
        assert!(!reply.replayed);
        assert_eq!(reply.result_schema_version, 1);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&reply.result_json).unwrap(),
            json!({"document_id":"doc", "title":title, "revision":sequence+1})
        );
    }

    // Read the document, both full-table counts and every sealed receipt
    // alongside its primary edit in one query at each observation point.
    let snapshot = |db: &rusqlite::Connection| -> Result<Vec<Vec<SqlValue>>> {
        let mut query = db
            .prepare(
                "SELECT r.*, o.*, r.command_id AS sealed_command_id,
                    d.title AS document_title, d.revision AS document_revision,
                    d.updated_at AS document_updated_at,
                    (SELECT count(*) FROM command_receipts) AS receipt_count,
                    (SELECT count(*) FROM edit_operations) AS operation_count
               FROM command_receipts r JOIN edit_operations o
                 ON o.id=r.operation_id AND o.command_id=r.command_id
                AND o.environment_id=r.environment_id AND o.project_id=r.project_id
                AND o.session_id=r.session_id AND o.transaction_id=r.transaction_id
                AND o.operation_group_id=r.operation_group_id AND o.operation_type=r.command_type
               JOIN documents d ON d.id=o.target_id
              WHERE o.session_id='editor' AND o.source='user' AND o.target_type='document'
                AND o.target_id='doc' AND o.operation_type='document.rename'
              ORDER BY o.sequence_no",
            )
            .code(SQL)?;
        let columns = query.column_count();
        let mut rows = query.query([]).code(SQL)?;
        let mut records = Vec::new();
        let mut primary_ids = std::collections::HashSet::new();
        for (id, sequence, old_title, new_title, reply) in expected {
            let row = rows
                .next()
                .code(SQL)?
                .expect("missing primary edit and receipt");
            assert_eq!(row.get::<_, String>("sealed_command_id").unwrap(), id);
            assert!(primary_ids.insert(row.get::<_, String>("operation_id").unwrap()));
            assert_eq!(
                row.get::<_, String>("result_json").unwrap(),
                reply.result_json
            );
            assert_eq!(row.get::<_, i64>("sequence_no").unwrap(), sequence);
            assert_eq!(
                row.get::<_, i64>("result_schema_version").unwrap(),
                reply.result_schema_version
            );
            assert_eq!(
                row.get::<_, String>("operation_data_json").unwrap(),
                json!({"title":new_title}).to_string()
            );
            assert_eq!(
                row.get::<_, String>("inverse_data_json").unwrap(),
                json!({"title":old_title}).to_string()
            );
            records.push(
                (0..columns)
                    .map(|column| row.get(column))
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .code(SQL)?,
            );
        }
        assert!(rows.next().code(SQL)?.is_none());
        Ok(records)
    };
    let registration = &project.registration_id;
    let before = host
        .run_bound_read(registration, project.generation, |db, _| snapshot(db))
        .unwrap();
    assert_eq!(
        document_state(&host, &project),
        ("Second title".into(), 3, 2, 2)
    );
    let source_binding = Registry::open(&host)
        .unwrap()
        .binding(registration)
        .unwrap();

    let host = host.with_inline_rename_recovery().unwrap();
    let capture = host
        .capture_project(
            &new_operation_id().unwrap(),
            registration,
            project.generation,
        )
        .unwrap();
    let offline = host
        .restore_offline(
            &new_operation_id().unwrap(),
            registration,
            &capture.capture_id,
            project.generation,
            &fixture.packages(),
            "recovered-edits",
        )
        .unwrap();
    drop(host);
    let host = fixture.host().with_inline_rename_recovery().unwrap();
    let OfflineRecovery::Ready(ready) = host
        .recover_offline_restore(&offline.operation_id, false)
        .unwrap()
    else {
        panic!("offline publication must be recoverable before activation");
    };
    assert_eq!(*ready, offline);
    assert_eq!(
        Registry::open(&host)
            .unwrap()
            .binding(registration)
            .unwrap(),
        source_binding
    );
    assert!(
        host.recover_restore_activation(&ready.activation_operation_id)
            .unwrap()
            .is_none()
    );
    let db = crate::connect(&ready.final_root.join(DATABASE), true).unwrap();
    assert_eq!(snapshot(&db).unwrap(), before);
    db.close().unwrap();

    let restored = host
        .activate_restored_project(&ready, project.generation)
        .unwrap();
    assert_eq!(restored.registration_id, *registration);
    assert_eq!(restored.project_id, project.project_id);
    assert_eq!(restored.generation, project.generation + 1);
    assert_eq!(
        Registry::open(&host)
            .unwrap()
            .binding(registration)
            .unwrap()
            .root_path,
        ready.final_root
    );
    let assert_unchanged = |point: &str| {
        let actual = host
            .run_bound_read(registration, restored.generation, |db, _| snapshot(db))
            .unwrap();
        assert_eq!(actual, before, "{point}");
    };
    assert_unchanged("before the first receipt recovery on the activated package");
    let service = CommandService::new(&host, &restored, permit);
    let latest = service.recover_receipt(second.as_bytes()).unwrap().unwrap();
    assert_unchanged("after recovering the second receipt");
    let earlier = service.recover_receipt(first.as_bytes()).unwrap().unwrap();
    assert_unchanged("after recovering the first receipt");
    for (recovered, sealed) in [(&latest, &second_reply), (&earlier, &first_reply)] {
        assert!(recovered.replayed);
        assert_eq!(recovered.result_json, sealed.result_json);
        assert_eq!(
            recovered.result_schema_version,
            sealed.result_schema_version
        );
    }
    assert_eq!(service.execute(first.as_bytes()).unwrap(), earlier);
    assert_unchanged("after retrying the first command");
    assert_eq!(service.execute(second.as_bytes()).unwrap(), latest);
    assert_unchanged("after retrying the second command");
}

#[test]
fn missing_primary_operation_rolls_back_the_entire_command() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(
            &new_operation_id().unwrap(),
            "missing-primary",
            "Synthetic project",
        )
        .unwrap();
    seed_document(&host, &project);
    super::super::command::EDIT_OPERATION_FAULT
        .with(|fault| fault.set(Some(super::super::command::EditOperationFault::OmitPrimary)));

    let request = rename_request(
        Environment::Development,
        &project,
        "missing-primary",
        1,
        "New title",
    )
    .to_string();
    let service = CommandService::new(&host, &project, permit);
    assert_eq!(
        service.execute(request.as_bytes()).unwrap_err().code,
        ErrorCode::MigrationFkCheckFailed
    );
    assert_eq!(service.recover_receipt(request.as_bytes()).unwrap(), None);
    assert_eq!(
        document_state(&host, &project),
        ("Old title".into(), 1, 0, 0)
    );
}

#[test]
fn another_valid_session_needs_its_own_authorization() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(
            &new_operation_id().unwrap(),
            "session-auth",
            "Synthetic project",
        )
        .unwrap();
    seed_document(&host, &project);
    host.test_d09_batch(&project.registration_id, project.generation, |tx| {
        tx.execute(
            "INSERT INTO edit_sessions (id, environment_id, project_id, editor_type, document_id,
                 started_at, last_activity_at)
             VALUES ('second-editor','development',?1,'novel','doc',1,1)",
            [&project.project_id],
        )
        .code(SQL)?;
        Ok(())
    })
    .unwrap();

    let service = CommandService::new(&host, &project, |access: CommandAccess<'_>| {
        match access.target {
            super::super::command::CommandTarget::RenameDocument {
                session_id: "editor",
                ..
            } => permit(access),
            _ => None,
        }
    });
    let mut request = rename_request(
        Environment::Development,
        &project,
        "restricted",
        1,
        "Changed",
    );
    let authorized = service.execute(request.to_string().as_bytes()).unwrap();
    request["payload"]["session_id"] = json!("second-editor");
    let encoded = request.to_string();
    assert_eq!(
        service.execute(encoded.as_bytes()).unwrap_err().code,
        ErrorCode::CommandPermissionDenied
    );
    assert_eq!(
        service
            .recover_receipt(encoded.as_bytes())
            .unwrap_err()
            .code,
        ErrorCode::CommandPermissionDenied
    );
    assert_eq!(document_state(&host, &project), ("Changed".into(), 2, 1, 1));
    request["payload"]["session_id"] = json!("editor");
    let replay = service
        .recover_receipt(request.to_string().as_bytes())
        .unwrap()
        .unwrap();
    assert_eq!(replay.result_json, authorized.result_json);
}

#[test]
fn dual_target_session_rejects_a_variant_that_became_inactive() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let project = host
        .new_project(
            &new_operation_id().unwrap(),
            "variant-session",
            "Synthetic project",
        )
        .unwrap();
    seed_document(&host, &project);
    host.test_d09_batch(&project.registration_id, project.generation, |tx| {
        tx.execute(
            "INSERT INTO structure_templates(id,project_id,name,created_at,updated_at)
             VALUES('template',?1,'Synthetic template',1,1)",
            [&project.project_id],
        ).code(SQL)?;
        tx.execute_batch(
            "INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at)
               VALUES('level','template',0,'Synthetic level',1,1);
             INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at)
               VALUES('node','work','template','level','Synthetic node',1,1);
             INSERT INTO content_variants(id,node_id,name,created_at,updated_at)
               VALUES('variant','node','Synthetic variant',1,1);
             UPDATE edit_sessions SET variant_id='variant' WHERE id='editor';",
        ).code(SQL)?;
        Ok(())
    }).unwrap();
    let service = CommandService::new(&host, &project, permit);
    let first = rename_request(
        Environment::Development,
        &project,
        "before-delete",
        1,
        "Before deletion",
    )
    .to_string();
    assert!(!service.execute(first.as_bytes()).unwrap().replayed);
    host.test_d09_batch(&project.registration_id, project.generation, |tx| {
        tx.execute(
            "UPDATE content_variants SET deleted_at=2 WHERE id='variant'",
            [],
        )
        .code(SQL)?;
        Ok(())
    })
    .unwrap();

    let blocked = rename_request(
        Environment::Development,
        &project,
        "after-delete",
        2,
        "Should not apply",
    )
    .to_string();
    assert_eq!(
        service.execute(blocked.as_bytes()).unwrap_err().code,
        ErrorCode::SessionNotOpen
    );
    assert_eq!(service.recover_receipt(blocked.as_bytes()).unwrap(), None);
    assert_eq!(
        document_state(&host, &project),
        ("Before deletion".into(), 2, 1, 1)
    );
}
