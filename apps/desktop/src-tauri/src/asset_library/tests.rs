use super::*;
use sha2::{Digest, Sha256};
use std::{cell::RefCell, collections::BTreeMap};

const PROJECT: &str = "11111111-2222-4333-8444-000000002001";
const ACTOR: &str = "11111111-2222-4333-8444-000000002002";
const WORK: &str = "11111111-2222-4333-8444-000000002003";
const DOCUMENT: &str = "11111111-2222-4333-8444-000000002004";
const FOREIGN: &str = "11111111-2222-4333-8444-000000002005";
const FOREIGN_WORK: &str = "11111111-2222-4333-8444-000000002006";

fn fixture() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;
        CREATE TEMP TABLE vss_migration_context(singleton INTEGER PRIMARY KEY,environment_id TEXT);
        INSERT INTO vss_migration_context VALUES(1,'development');",
    )
    .unwrap();
    for migration in [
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
        db.execute_batch(migration).unwrap();
    }
    seed(&db);
    db.execute_batch(include_str!(
        "../../../../../crates/migration-runner/database/migrations/016_asset_library.sql"
    ))
    .unwrap();
    db
}

fn seed(db: &Connection) {
    db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'合成',1,1),(?2,'隔离',1,1)",
        params![PROJECT, FOREIGN],
    )
    .unwrap();
    db.execute("INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'本作品',1,1),(?3,?4,'其他',1,1)",
        params![WORK,PROJECT,FOREIGN_WORK,FOREIGN]).unwrap();
    db.execute("INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?1,?2,'当前文档',1,1)",params![DOCUMENT,WORK]).unwrap();
}

fn input(bytes: &[u8]) -> Input {
    let media = media::identify(bytes);
    Input {
        name: "同名输入.bin".into(),
        size: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(bytes)),
        media,
        dimensions: media::dimensions(media.mime, bytes),
    }
}

fn importing(revision: i64, asset_id: Option<String>) -> ImportRequest {
    ImportRequest {
        project_id: PROJECT.into(),
        document_id: DOCUMENT.into(),
        expected_revision: revision,
        command_id: ids::new_id().unwrap(),
        token: ids::new_id().unwrap(),
        asset_id,
    }
}

fn editing(revision: i64, action: Value) -> Request {
    serde_json::from_value(
        json!({"projectId":PROJECT,"documentId":DOCUMENT,"expectedRevision":revision,
        "commandId":ids::new_id().unwrap(),"action":action}),
    )
    .unwrap()
}

fn digest(raw: &[u8]) -> String {
    format!("{:x}", Sha256::digest(raw))
}

fn files(
    already: &RefCell<BTreeMap<String, Vec<u8>>>,
    file: &Physical,
    create: bool,
    bytes: &[u8],
) -> Result<(), String> {
    let mut existing = already.borrow_mut();
    if create {
        existing
            .entry(file.relative.clone())
            .or_insert_with(|| bytes.to_vec());
    }
    let stored = existing.get(&file.relative).ok_or(MISSING)?;
    require(digest(stored) == file.sha256, CHANGED)
}

#[test]
fn same_names_distinct_bytes_and_repeated_content_reuse_immutable_files() {
    let mut db = fixture();
    let stored = RefCell::new(BTreeMap::new());
    let bytes1 = b"first synthetic file";
    let bytes2 = b"other synthetic file";
    let ingest = |db: &mut Connection, request: &ImportRequest, bytes: &[u8]| {
        import(db, ACTOR, request, &input(bytes), |file, create| {
            files(&stored, file, create, bytes)
        })
    };
    let original = importing(0, None);
    let first = ingest(&mut db, &original, bytes1).unwrap();
    let asset = first.selected_asset_id.unwrap();
    let initial = first.selected_version_id.unwrap();
    assert_eq!(ingest(&mut db, &original, bytes1).unwrap().revision, 1);
    let duplicate = ingest(&mut db, &importing(1, None), bytes1).unwrap();
    assert_eq!(duplicate.selected_asset_id.as_deref(), Some(asset.as_str()));
    assert_eq!(stored.borrow().len(), 1);
    let distinct = ingest(&mut db, &importing(2, None), bytes2).unwrap();
    assert_ne!(distinct.selected_asset_id.as_deref(), Some(asset.as_str()));
    let updated = ingest(&mut db, &importing(3, Some(asset.clone())), bytes2).unwrap();
    let newest = updated.selected_version_id.unwrap();
    assert_ne!(newest, initial);
    assert_eq!(stored.borrow().len(), 2);
    let (_, before) = storage::resolve(&db, PROJECT, &asset, Some(&initial)).unwrap();
    let (_, after) = storage::resolve(&db, PROJECT, &asset, Some(&newest)).unwrap();
    assert_eq!(stored.borrow()[&before.relative], bytes1);
    assert_eq!(stored.borrow()[&after.relative], bytes2);
    assert!(storage::resolve(&db, FOREIGN, &asset, Some(&newest)).is_err());
    assert_eq!(
        updated
            .versions
            .iter()
            .filter(|row| row["assetId"] == asset)
            .count(),
        2
    );
}

#[test]
fn files_survive_receipt_failure_and_the_same_command_can_retry() {
    let mut db = fixture();
    let stored = RefCell::new(BTreeMap::new());
    let bytes = b"retained synthetic evidence";
    let request = importing(0, None);
    db.execute_batch(
        "CREATE TRIGGER synthetic_fail BEFORE INSERT ON command_receipts
        WHEN NEW.command_type='asset.import' BEGIN SELECT RAISE(ABORT,'synthetic'); END;",
    )
    .unwrap();
    assert!(
        import(&mut db, ACTOR, &request, &input(bytes), |file, create| {
            files(&stored, file, create, bytes)
        })
        .is_err()
    );
    assert_eq!(stored.borrow().len(), 1);
    assert!(read(&db, PROJECT).unwrap().assets.is_empty());
    db.execute_batch("DROP TRIGGER synthetic_fail").unwrap();
    let saved = import(&mut db, ACTOR, &request, &input(bytes), |file, create| {
        files(&stored, file, create, bytes)
    })
    .unwrap();
    assert_eq!(saved.revision, 1);
    let asset = saved.selected_asset_id.unwrap();
    assert_eq!(stored.borrow().len(), 1);
    let attach = |target| {
        json!({"kind":"addReference","reference":{"id":ids::new_id().unwrap(),"assetId":asset,
        "targetType":"work","targetId":target,"usageRole":"参考"}})
    };
    assert_eq!(
        mutate(
            &mut db,
            ACTOR,
            &editing(1, attach(FOREIGN_WORK)),
            |_| Ok(())
        )
        .err()
        .as_deref(),
        Some(SCOPE)
    );
    let valid = mutate(&mut db, ACTOR, &editing(1, attach(WORK)), |_| Ok(())).unwrap();
    assert_eq!(valid.references[0]["targetId"], WORK);
    let result = mutate(
        &mut db,
        ACTOR,
        &editing(2, json!({"kind":"verifyAsset","id":asset})),
        |_| Err(CHANGED.into()),
    )
    .unwrap();
    assert_eq!(result.assets[0]["availability"], "hash_mismatch");
    assert_eq!(stored.borrow().len(), 1);
}

#[test]
fn media_preview_filters_active_formats_and_bounds_decoded_size() {
    assert_eq!(
        media::identify(b"<svg><script>ignored</script></svg>").kind,
        "attachment"
    );
    assert_eq!(media::identify(b"1234ftypisom").mime, "video/mp4");
    assert_eq!(media::identify(b"RIFF9999WAVE").mime, "audio/wav");
    let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
    png.extend_from_slice(&[0, 0, 0, 4, 0, 0, 0, 5]);
    assert_eq!(media::identify(&png).mime, "image/png");
    assert_eq!(media::dimensions("image/png", &png), Some((4, 5)));
    png[16] = 0xff;
    assert_eq!(media::dimensions("image/png", &png), None);
    assert_eq!(media::dimensions("image/jpeg", &png), None);
    assert_eq!(media::encode(b"ab\x00\xff"), "YWIA/w==");
    let mut frames = b"GIF89a\x01\x00\x01\x00\x00\x00\x00".to_vec();
    let frame = b"\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x00";
    frames.extend_from_slice(frame);
    frames.push(0x3b);
    assert!(media::static_image("image/gif", &frames));
    frames.pop();
    frames.extend_from_slice(frame);
    frames.push(0x3b);
    assert!(!media::static_image("image/gif", &frames));
}

#[test]
fn archived_document_and_retargeted_receipts_cannot_authorize_asset_writes() {
    let mut db = fixture();
    let bytes = b"synthetic scope proof";
    let job = importing(0, None);
    db.execute(
        "UPDATE documents SET status='archived' WHERE id=?1",
        [DOCUMENT],
    )
    .unwrap();
    let ingest = |db: &mut Connection| {
        import(db, ACTOR, &job, &input(bytes), |_, _| {
            panic!("unauthorized file operation")
        })
    };
    assert!(ingest(&mut db).is_err());
    assert!(
        read(&db, PROJECT)
            .unwrap()
            .targets
            .iter()
            .all(|row| row["id"] != DOCUMENT)
    );
    db.execute(
        "UPDATE documents SET status='draft' WHERE id=?1",
        [DOCUMENT],
    )
    .unwrap();
    let stored = RefCell::new(BTreeMap::new());
    let saved = import(&mut db, ACTOR, &job, &input(bytes), |file, create| {
        files(&stored, file, create, bytes)
    })
    .unwrap();
    assert_eq!(saved.revision, 1);
    db.execute(
        "UPDATE edit_operations SET target_id=?1 WHERE command_id=?2",
        params![ids::new_id().unwrap(), job.command_id],
    )
    .unwrap();
    assert_eq!(
        ingest(&mut db).err().as_deref(),
        Some("MIGRATION_SQL_FAILED")
    );
    assert_eq!(read(&db, PROJECT).unwrap().revision, 1);
    assert_eq!(stored.borrow().len(), 1);
}
