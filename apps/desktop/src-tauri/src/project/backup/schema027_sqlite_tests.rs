//! Portable SQLite coverage for the same online-copy implementation. Native
//! directory pinning, registration and preservation manifests are Windows tests.
use crate::{
    asset_library::{self, fixture::Picker},
    bootstrap, ids, project_workspaces, prompt_tasks, save, studio_tests, work_relations,
};
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, from_value, json};
use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
};
use vss_migration_runner::desktop_development;

#[path = "sqlite_snapshot.rs"]
mod sqlite_snapshot;
#[path = "schema028_upgrade_tests.rs"]
mod upgrade;

fn id() -> String {
    ids::new_id().unwrap()
}

fn new_database(root: &Path) -> PathBuf {
    fs::create_dir(root).unwrap();
    fs::create_dir(root.join("data")).unwrap();
    root.join("data/project.sqlite3")
}

fn read_domains(db: &Connection, project: &str, document: &str) -> Value {
    json!([
        work_relations::load(db, project, document).unwrap(),
        prompt_tasks::load(db, project, document).unwrap(),
        project_workspaces::load(db, project, document).unwrap(),
        asset_library::read(db, project).unwrap(),
    ])
}

fn copy_new(source: &Path, destination: &Path) {
    let mut output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(destination)
        .unwrap();
    io::copy(&mut File::open(source).unwrap(), &mut output).unwrap();
    output.sync_all().unwrap();
}

#[test]
fn sqlite_snapshot_and_exclusive_restore_keep_cross_domain_rows_from_one_read_transaction() {
    let tmp = tempfile::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    let source_path = new_database(&origin);
    let project = id();
    let actor = id();
    bootstrap::initialize(&origin, &source_path, &project, "SQLite 保全合成").unwrap();
    let mut source = studio_tests::migrate_and_connect(&origin, &source_path, &project);
    let first = save::create_work(&mut source, &project, &actor, "原著", &id()).unwrap();
    let second = save::create_work(&mut source, &project, &actor, "续篇", &id()).unwrap();
    let doc = &first.document_id;
    let chapter = &first.chapters[0].id;
    let original = "甲🌊\r\n归航";
    let revision = save::save(
        &mut source,
        &project,
        &actor,
        save::Edit {
            document: doc,
            chapter: Some(chapter),
            expected: first.revision,
            text: original,
            command: &id(),
        },
    )
    .unwrap();
    let prior_work =
        json!(work_relations::load(&source, &project, doc).unwrap())["snapshot"].clone();
    work_relations::commit(
        &mut source,
        &project,
        &actor,
        &from_value(json!({
            "projectId":project,"documentId":doc,"expectedSnapshot":prior_work,"commandId":id(),
            "edit":{"kind":"create","source":second.id,"target":first.id,
                    "fields":{"relationType":"续作","description":"合成关系"}}
        }))
        .unwrap(),
    )
    .unwrap();
    prompt_tasks::commit(
        &mut source,
        &project,
        &actor,
        &from_value(json!({
            "projectId":project,"workId":first.id,"documentId":doc,"chapterId":chapter,
            "commandId":id(),"expectedRevision":revision,"start":1,"end":6,
            "selectedText":"🌊\n归航","taskType":"复核","promptText":"保留这段选区。"
        }))
        .unwrap(),
    )
    .unwrap();
    let prior_workspace =
        json!(project_workspaces::load(&source, &project, doc).unwrap())["snapshot"].clone();
    project_workspaces::commit(&mut source, &project, &actor, &from_value(json!({
        "projectId":project,"documentId":doc,"expectedSnapshot":prior_workspace,"commandId":id(),
        "edit":{"kind":"create","name":"备份试验","description":"合成布局",
                "preset":{"name":"单窗","profile":"single","geometry":{"tree":{"id":"script","kind":"script"}}}}
    })).unwrap()).unwrap();
    let mut picker = Picker::default();
    let asset_source = picker.choose().unwrap();
    picker
        .import(
            &mut source,
            &origin,
            &actor,
            &from_value(json!({
                "projectId":project,"documentId":doc,"commandId":id(),"expectedRevision":0,
                "token":asset_source["token"],"assetId":null
            }))
            .unwrap(),
        )
        .unwrap();

    let archive = tmp.path().join("snapshot.sqlite");
    File::create_new(&archive).unwrap();
    let mut snapshot =
        Connection::open_with_flags(&archive, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    let expected = read_domains(&source, &project, doc);
    let transaction = source.transaction().unwrap();
    let stored_path: String = transaction
        .query_row(
            "SELECT relative_path FROM assets WHERE project_id=?1",
            params![project],
            |r| r.get(0),
        )
        .unwrap();
    let archived_asset = tmp.path().join("snapshot.png");
    copy_new(&origin.join(&stored_path), &archived_asset);
    sqlite_snapshot::copy(&transaction, &mut snapshot, || Ok(())).unwrap();
    transaction.commit().unwrap();
    snapshot.close().unwrap();
    let snapshot_bytes = fs::read(&archive).unwrap();

    save::save(
        &mut source,
        &project,
        &actor,
        save::Edit {
            document: doc,
            chapter: Some(chapter),
            expected: revision,
            text: "之后的正文",
            command: &id(),
        },
    )
    .unwrap();
    let source_bytes = fs::read(&source_path).unwrap();
    let restore_root = tmp.path().join("restored");
    let destination = new_database(&restore_root);
    fs::create_dir(restore_root.join("assets")).unwrap();
    copy_new(&archive, &destination);
    let restored_asset = restore_root.join(stored_path);
    copy_new(&archived_asset, &restored_asset);
    let restored =
        Connection::open_with_flags(&destination, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let ctx = bootstrap::context(&restore_root, &destination, &project).unwrap();
    desktop_development::verify_snapshot(&restored, &ctx, desktop_development::MAXIMUM_SCHEMA)
        .unwrap();
    assert!(restored.is_readonly(rusqlite::MAIN_DB).unwrap());
    assert_eq!(read_domains(&restored, &project, doc), expected);
    assert_ne!(read_domains(&source, &project, doc), expected);
    assert_eq!(
        crate::manuscripts::get(&restored, &project, doc)
            .unwrap()
            .chapters[0]
            .text,
        original
    );
    assert_eq!(fs::read(&destination).unwrap(), snapshot_bytes);
    assert_eq!(fs::read(&archive).unwrap(), snapshot_bytes);
    assert_eq!(fs::read(&source_path).unwrap(), source_bytes);
    assert_eq!(
        fs::read(restored_asset).unwrap(),
        include_bytes!("../../../../tests/fixtures/shoreline-1.png")
    );
}
