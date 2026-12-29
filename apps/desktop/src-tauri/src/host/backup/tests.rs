use super::*;

#[test]
fn jobs_are_unique_exclusive_and_cancel_independently_of_desktop_lock() {
    let state = BackupState::default();
    let project = ids::new_id().unwrap();
    let id = ids::new_id().unwrap();
    let job = state.begin(&project, id.clone(), true).unwrap();
    assert!(
        state
            .begin(&project, ids::new_id().unwrap(), false)
            .is_err()
    );
    state.cancel_automatic(&project);
    assert!(job.flag.load(Ordering::Acquire));
    drop(job);
    assert!(state.begin(&project, id, false).is_err());
    assert!(state.begin(&project, ids::new_id().unwrap(), true).is_err());
    // Disabling scheduled work does not disable explicitly requested manual work.
    let manual = state
        .begin(&project, ids::new_id().unwrap(), false)
        .unwrap();
    state.shutdown();
    assert!(manual.flag.load(Ordering::Acquire));
    assert!(
        state
            .begin(&ids::new_id().unwrap(), ids::new_id().unwrap(), false)
            .is_err()
    );
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::fs;

    fn fixture() -> (tempfile::TempDir, FolderGuard, String) {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("Development-profile");
        let root = dir.path().join("synthetic-project");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&root).unwrap();
        let database = root.join("synthetic.db");
        fs::write(&database, b"synthetic registration only").unwrap();
        let project = ids::new_id().unwrap();
        crate::binding::Binding::register(&profile, &root, &database, &project, "合成备份测试")
            .unwrap();
        let profile = FolderGuard::open(&profile).unwrap();
        (dir, profile, project)
    }

    #[test]
    fn settings_roundtrip_and_generation_conflicts_never_overwrite() {
        let (dir, profile, project) = fixture();
        let destination = dir.path().join("backups");
        fs::create_dir(&destination).unwrap();
        let folder = FolderGuard::open(&destination).unwrap();
        let mut settings = storage::load(profile.path(), &project).unwrap();
        assert!(!settings.enabled);
        assert_eq!(settings.interval_minutes, 30);
        let mut stale = settings.clone();
        settings.enabled = true;
        settings.interval_minutes = 17;
        settings.directory = Some(Directory::capture(&folder).unwrap());
        storage::save(&profile, &mut settings).unwrap();
        assert!(storage::save(&profile, &mut stale).is_err());
        let restored = storage::load(profile.path(), &project).unwrap();
        assert!(restored.enabled);
        assert_eq!(restored.interval_minutes, 17);
        restored.directory.unwrap().open().unwrap();
    }

    #[test]
    fn persisted_folder_identity_rejects_replacement_at_same_path() {
        let (dir, _, _) = fixture();
        let destination = dir.path().join("backups");
        fs::create_dir(&destination).unwrap();
        let binding = {
            let folder = FolderGuard::open(&destination).unwrap();
            Directory::capture(&folder).unwrap()
        };
        fs::rename(&destination, dir.path().join("original-backups")).unwrap();
        fs::create_dir(&destination).unwrap();
        assert!(binding.open().is_err());
    }

    #[test]
    fn native_tokens_are_bound_to_project_purpose_and_expiration() {
        let (dir, _, project) = fixture();
        let folder = Arc::new(FolderGuard::open(dir.path()).unwrap());
        let state = BackupState::default();
        let token = ids::new_id().unwrap();
        state.inner.lock().unwrap().tokens.insert(
            token.clone(),
            Token {
                project: project.clone(),
                purpose: Purpose::Backup,
                folder,
                created: Instant::now(),
            },
        );
        assert!(state.token(&token, &project, Purpose::Backup).is_ok());
        assert!(state.token(&token, &project, Purpose::Restore).is_err());
        assert!(
            state
                .token(&token, &ids::new_id().unwrap(), Purpose::Backup)
                .is_err()
        );
        state
            .inner
            .lock()
            .unwrap()
            .tokens
            .get_mut(&token)
            .unwrap()
            .created = Instant::now() - Duration::from_secs(1801);
        assert!(state.token(&token, &project, Purpose::Backup).is_err());
    }

    #[test]
    fn corruption_or_hardlink_of_latest_catalog_fails_closed() {
        let (dir, profile, project) = fixture();
        let mut catalog = storage::load(profile.path(), &project).unwrap();
        storage::save(&profile, &mut catalog).unwrap();
        let latest = profile
            .path()
            .join(format!("{project}.dev-backups-00000000000000000001.json"));
        let link = dir.path().join("foreign-link");
        fs::hard_link(&latest, &link).unwrap();
        assert!(storage::load(profile.path(), &project).is_err());
        fs::remove_file(&link).unwrap();
        fs::write(&latest, b"broken").unwrap();
        assert!(storage::load(profile.path(), &project).is_err());
    }

    #[test]
    fn restore_requires_both_a_successful_check_and_its_saved_manifest() {
        let (dir, profile, project) = fixture();
        let mut catalog = storage::load(profile.path(), &project).unwrap();
        let folder = FolderGuard::open(dir.path()).unwrap();
        let mut report = Report {
            id: ids::new_id().unwrap(),
            project_id: project.clone(),
            created_at: 1,
            schema: 4,
            files: 3,
            bytes: 16384,
            path: dir.path().to_owned(),
            manifest_sha256: None,
        };
        // An old catalog can say "verified" but have no manifest digest.
        let directory = Directory::capture(&folder).unwrap();
        catalog.put(report.clone(), directory.clone()).unwrap();
        storage::save(&profile, &mut catalog).unwrap();
        let mut catalog = storage::load(profile.path(), &project).unwrap();
        assert!(restore_manifest(catalog.entry(&report.id).unwrap()).is_err());
        let digest = "a".repeat(64);
        report.manifest_sha256 = Some(digest.clone());
        // A successful backup_verify records the digest on that same folder.
        catalog.put(report.clone(), directory.clone()).unwrap();
        for status in [Verification::Failed, Verification::Unchecked] {
            catalog.entries[0].verification = status;
            storage::save(&profile, &mut catalog).unwrap();
            catalog = storage::load(profile.path(), &project).unwrap();
            assert!(restore_manifest(catalog.entry(&report.id).unwrap()).is_err());
            catalog.put(report.clone(), directory.clone()).unwrap();
            assert_eq!(
                restore_manifest(catalog.entry(&report.id).unwrap()).unwrap(),
                digest
            );
        }
    }

    #[test]
    fn catalog_does_not_accept_unknown_or_cross_project_backups() {
        let (dir, profile, project) = fixture();
        let mut catalog = storage::load(profile.path(), &project).unwrap();
        assert!(catalog.entry("../other").is_err());
        assert!(catalog.entry(&ids::new_id().unwrap()).is_err());
        let folder = FolderGuard::open(dir.path()).unwrap();
        let report = Report {
            id: ids::new_id().unwrap(),
            project_id: ids::new_id().unwrap(),
            created_at: 1,
            schema: 4,
            files: 0,
            bytes: 0,
            path: dir.path().to_owned(),
            manifest_sha256: None,
        };
        assert!(
            catalog
                .put(report, Directory::capture(&folder).unwrap())
                .is_err()
        );
    }
}
