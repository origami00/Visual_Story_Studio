use super::*;

pub(super) struct Fixture {
    _temp: tempfile::TempDir,
    pub(super) profile: PathBuf,
    pub(super) root: PathBuf,
    pub(super) destination: PathBuf,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("profile");
        let root = temp.path().join("合成项目");
        let destination = temp.path().join("备份");
        for path in [&profile, &root, &destination] {
            fs::create_dir(path).unwrap();
        }
        Self {
            _temp: temp,
            profile,
            root,
            destination,
        }
    }
    pub(super) fn project(&self) -> Project {
        Project::create(
            &self.profile,
            FolderGuard::open(&self.root).unwrap(),
            "测试项目",
        )
        .unwrap()
    }
    pub(super) fn destination(&self) -> FolderGuard {
        FolderGuard::open(&self.destination).unwrap()
    }
}

#[test]
fn snapshot_preserves_current_text_assets_and_existing_migration_backups() {
    let fixture = Fixture::new();
    let mut project = fixture.project();
    let work = project
        .create_work("合成作品", &ids::new_id().unwrap())
        .unwrap();
    project
        .save_text(
            &work.document_id,
            work.revision,
            "未归档正文\r\n第二行",
            &ids::new_id().unwrap(),
        )
        .unwrap();
    fs::create_dir(fixture.root.join("素材")).unwrap();
    fs::create_dir(fixture.root.join("空目录")).unwrap();
    fs::write(fixture.root.join("素材/原始.bin"), [0, 1, 255, 42]).unwrap();
    let before = fs::read(fixture.root.join(DATABASE)).unwrap();
    let result = project
        .create_backup(
            &fixture.profile,
            &fixture.destination(),
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(before, fs::read(fixture.root.join(DATABASE)).unwrap());
    assert_eq!(
        fs::read(result.path.join("project/素材/原始.bin")).unwrap(),
        [0, 1, 255, 42]
    );
    assert!(result.path.join("project/空目录").is_dir());
    assert!(result.path.join("project/backups/pre-migration").is_dir());
    let db = Connection::open_with_flags(
        result.path.join("project/data/project.sqlite3"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let restored = manuscripts::get(&db, project.id(), &work.document_id).unwrap();
    assert!(
        restored
            .chapters
            .iter()
            .any(|c| c.text == "未归档正文\r\n第二行")
    );
    let verified = project
        .verify_backup(&fixture.profile, &FolderGuard::open(&result.path).unwrap())
        .unwrap();
    assert_eq!(verified.bytes, result.bytes);
    assert_eq!(verified.files, result.files);
    // A second backup is independent, with no overwrite of the first bundle.
    let index_before = fs::read(result.path.join(INDEX)).unwrap();
    let second = project
        .create_backup(
            &fixture.profile,
            &fixture.destination(),
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_ne!(second.path, result.path);
    assert_eq!(index_before, fs::read(result.path.join(INDEX)).unwrap());
}

#[test]
fn verification_rejects_tampering_extra_files_and_missing_files_without_repair() {
    let fixture = Fixture::new();
    let project = fixture.project();
    fs::write(fixture.root.join("asset.bin"), b"original").unwrap();
    let report = project
        .create_backup(
            &fixture.profile,
            &fixture.destination(),
            &AtomicBool::new(false),
        )
        .unwrap();
    let bundle = FolderGuard::open(&report.path).unwrap();
    let asset = report.path.join("project/asset.bin");
    fs::write(&asset, b"tampered").unwrap();
    assert!(project.verify_backup(&fixture.profile, &bundle).is_err());
    assert_eq!(fs::read(&asset).unwrap(), b"tampered");
    fs::write(&asset, b"original").unwrap();
    fs::write(report.path.join("project/unlisted"), b"extra").unwrap();
    assert!(project.verify_backup(&fixture.profile, &bundle).is_err());
    fs::remove_file(report.path.join("project/unlisted")).unwrap();
    fs::remove_file(&asset).unwrap();
    assert!(project.verify_backup(&fixture.profile, &bundle).is_err());
    assert!(!asset.exists());
    assert_eq!(
        fs::read(fixture.root.join("asset.bin")).unwrap(),
        b"original"
    );
}

#[test]
fn refuses_recursive_destinations_cancelled_jobs_and_hardlinked_assets() {
    let fixture = Fixture::new();
    let project = fixture.project();
    assert!(
        project
            .create_backup(
                &fixture.profile,
                &fixture.destination(),
                &AtomicBool::new(true)
            )
            .is_err()
    );
    assert_eq!(fs::read_dir(&fixture.destination).unwrap().count(), 0);
    assert!(
        project
            .create_backup(
                &fixture.profile,
                &FolderGuard::open(&fixture.root).unwrap(),
                &AtomicBool::new(false)
            )
            .is_err()
    );
    let asset = fixture.root.join("asset");
    fs::write(&asset, b"keep").unwrap();
    fs::hard_link(&asset, fixture.root.join("linked")).unwrap();
    assert!(
        project
            .create_backup(
                &fixture.profile,
                &fixture.destination(),
                &AtomicBool::new(false)
            )
            .is_err()
    );
    assert_eq!(fs::read_dir(&fixture.destination).unwrap().count(), 0);
    assert_eq!(fs::read(asset).unwrap(), b"keep");
}

#[test]
fn does_not_validate_backups_for_a_different_active_project() {
    let first = Fixture::new();
    let project = first.project();
    let report = project
        .create_backup(
            &first.profile,
            &first.destination(),
            &AtomicBool::new(false),
        )
        .unwrap();
    let other = Fixture::new();
    let other_project = other.project();
    assert!(
        other_project
            .verify_backup(&other.profile, &FolderGuard::open(&report.path).unwrap())
            .is_err()
    );
    assert!(
        project
            .create_backup(
                &other.profile,
                &first.destination(),
                &AtomicBool::new(false)
            )
            .is_err()
    );
}

#[test]
fn refuses_unresolved_database_journals_and_incomplete_bundles() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let journal = fixture.root.join("data/project.sqlite3-wal");
    fs::write(&journal, b"preserve recovery evidence").unwrap();
    assert!(
        project
            .create_backup(
                &fixture.profile,
                &fixture.destination(),
                &AtomicBool::new(false)
            )
            .is_err()
    );
    assert_eq!(fs::read(&journal).unwrap(), b"preserve recovery evidence");
    assert!(
        project
            .verify_backup(&fixture.profile, &fixture.destination())
            .is_err()
    );
}

#[test]
fn repeated_backups_copy_the_locked_file_without_releasing_it() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let lock = fixture.root.join(MIGRATION_LOCK);
    let probe = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&lock)
        .unwrap();
    let mut owner = &project._migration_lock;
    let sentinel = b"synthetic lock bytes";
    owner.write_all(sentinel).unwrap();
    owner.sync_all().unwrap();
    for _ in 0..2 {
        let report = project
            .create_backup(
                &fixture.profile,
                &fixture.destination(),
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(
            fs::read(report.path.join(PAYLOAD).join(MIGRATION_LOCK)).unwrap(),
            sentinel
        );
        assert!(matches!(
            probe.try_lock(),
            Err(std::fs::TryLockError::WouldBlock)
        ));
    }
    drop(project);
    probe.try_lock().unwrap();
}

#[test]
fn matching_file_list_cannot_hide_a_missing_migration_lock() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let report = project
        .create_backup(
            &fixture.profile,
            &fixture.destination(),
            &AtomicBool::new(false),
        )
        .unwrap();
    let bundle = FolderGuard::open(&report.path).unwrap();
    let path = report.path.join(INDEX);
    let mut index: Index = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    index.files.retain(|file| file.path != MIGRATION_LOCK);
    fs::write(&path, serde_json::to_vec_pretty(&index).unwrap()).unwrap();
    let missing = report.path.join(PAYLOAD).join(MIGRATION_LOCK);
    fs::remove_file(&missing).unwrap();
    assert!(project.verify_backup(&fixture.profile, &bundle).is_err());
    assert!(!missing.exists());
    assert!(fixture.root.join(MIGRATION_LOCK).is_file());
}
