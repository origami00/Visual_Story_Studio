// Compiled as a cfg(test) module alongside the unchanged native #78 sources.
use crate::{bootstrap, folder::FolderGuard, ids, project::Project};
use std::fs;

#[path = "upgrade_service_support.rs"]
mod support;
use support::*;

#[test]
#[ignore = "requires the isolated Windows upgrade service driver"]
fn create_source() {
    let root = fixture_root();
    let project_root = root.join("project");
    let profile = root.join("bindings");
    fs::create_dir(&profile).unwrap();
    fs::create_dir(&project_root).unwrap();
    let mut project = Project::create(
        &profile,
        FolderGuard::open(&project_root).unwrap(),
        "合成旧项目",
    )
    .unwrap();
    let work = project
        .create_work("合成旧稿", &ids::new_id().unwrap())
        .unwrap();
    let chapter = work.chapters[0].id.clone();
    let revision = project
        .save_text(
            &work.document_id,
            work.revision,
            BODY,
            &ids::new_id().unwrap(),
        )
        .unwrap();
    let version = project
        .name_version(
            &work.document_id,
            &chapter,
            revision,
            "升级前版本",
            "",
            &ids::new_id().unwrap(),
        )
        .unwrap();
    assert_eq!(
        project
            .history_preview(&work.document_id, &chapter, &version)
            .unwrap(),
        BODY
    );
    let project_id = project.id().to_owned();
    drop(project);

    let database = database(&project_root);
    let (body, receipts) = inspect(&database, LEGACY_SCHEMA);
    assert_eq!(body, BODY);
    assert_eq!(receipts, 3);
    let source = Source {
        project: project_id.clone(),
        work: work.id,
        document: work.document_id,
        chapter,
        version,
        database_sha: digest(&database),
        binding_sha: digest(&binding(&root, &project_id)),
        marker_sha: digest(&project_root.join("project.vss-dev.json")),
        receipts,
    };
    write_new(
        &root.join("source.json"),
        &serde_json::to_vec(&source).unwrap(),
    );
}

#[test]
#[ignore = "requires the isolated Windows upgrade service driver"]
fn refuse_upgraded_and_unregistered_copy() {
    let root = fixture_root();
    let profile = root.join("bindings");
    let source = source(&root);
    let live = root.join("project");
    let copy = root.join("offline-004");
    assert_eq!(
        inspect(&database(&copy), LEGACY_SCHEMA),
        (BODY.into(), source.receipts)
    );
    bootstrap::verify(&copy, &database(&copy), &source.project).unwrap();
    let open = |path: &std::path::Path| {
        Project::open(
            &profile,
            FolderGuard::open(path).unwrap(),
            Some(&source.project),
        )
        .err()
        .expect("legacy open must fail")
    };
    assert!(open(&live).contains("DATABASE_SCHEMA_NEWER_THAN_APP"));
    assert!(open(&copy).contains("项目路径、文件夹或数据库已变更"));
    assert_eq!(digest(&binding(&root, &source.project)), source.binding_sha);
    assert_eq!(
        digest(&live.join("project.vss-dev.json")),
        source.marker_sha
    );
}
