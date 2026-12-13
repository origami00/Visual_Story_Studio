//! Restore a verified preservation bundle into a fresh independent location.
//! Deliberately does not call Binding::register or Project::open: the original
//! project identity cannot authorize adoption of a different NTFS file identity.
use super::*;

const RESTORE_FAILED: &str =
    "安全副本恢复未完成，请保留新目录检查；原项目、原备份和登记信息未被修改。";

pub(super) fn within(candidate: &Path, root: &Path) -> Result<bool, String> {
    // Canonical paths are local NTFS paths checked by FolderGuard. Compare
    // components case-insensitively as a conservative rejection rule, never as
    // evidence that two directories or project identities are equivalent.
    let candidate = candidate.canonicalize().map_err(|_| INVALID)?;
    let root = root.canonicalize().map_err(|_| INVALID)?;
    let candidate: Vec<_> = candidate
        .components()
        .map(|v| v.as_os_str().to_string_lossy().to_uppercase())
        .collect();
    let root: Vec<_> = root
        .components()
        .map(|v| v.as_os_str().to_string_lossy().to_uppercase())
        .collect();
    Ok(candidate.starts_with(&root))
}

impl Project {
    /// Return the restored project-data path, not an activated project. The
    /// enclosing directory retains backup.json for independent verification.
    /// Interrupted output stays in place and must never be retried in place.
    pub(crate) fn restore_backup(
        &self,
        profile: &Path,
        backup: &FolderGuard,
        destination: &FolderGuard,
        expected_manifest: &str,
        flag: &AtomicBool,
    ) -> Result<BackupReport, String> {
        cancelled(flag)?;
        destination.require_creation_access()?;
        if within(destination.path(), self.directory.path())?
            || within(destination.path(), backup.path())?
        {
            return Err("请选择原项目及原备份之外的文件夹恢复安全副本。".into());
        }
        // Hold all source files without write/delete sharing before the second
        // verification. Keep these handles until destination verification ends.
        let index_file = regular(&backup.path().join(INDEX), false)?;
        let mut index_bytes = Vec::new();
        (&index_file)
            .take(32 * 1024 * 1024 + 1)
            .read_to_end(&mut index_bytes)
            .map_err(|_| INVALID)?;
        if index_bytes.len() > 32 * 1024 * 1024
            || format!("{:x}", Sha256::digest(&index_bytes)) != expected_manifest
        {
            return Err("备份清单内容已变化，未恢复副本。".into());
        }
        let index: Index = serde_json::from_slice(&index_bytes).map_err(|_| INVALID)?;
        let source_root = FolderGuard::open(&backup.path().join(PAYLOAD))?;
        let source = inventory(&source_root, false, flag)?;
        self.verify_backup_cancelled(profile, backup, flag)?;
        if source
            .files
            .iter()
            .map(|e| &e.0)
            .ne(index.files.iter().map(|e| &e.path))
            || source
                .directories
                .iter()
                .map(|e| &e.0)
                .ne(index.directories.iter())
        {
            return Err(INVALID.into());
        }
        cancelled(flag)?;
        let path = destination
            .path()
            .join(format!("vss-restore-{}", ids::new_id()?));
        fs::create_dir(&path).map_err(|_| RESTORE_FAILED)?;
        let restored = FolderGuard::open(&path)?;
        fs::create_dir(path.join(PAYLOAD)).map_err(|_| RESTORE_FAILED)?;
        let payload = FolderGuard::open(&path.join(PAYLOAD))?;
        let mut pins = Vec::new();
        for (relative, _) in &source.directories {
            cancelled(flag)?;
            let target = payload.path().join(relative);
            fs::create_dir(&target).map_err(|_| RESTORE_FAILED)?;
            pins.push(FolderGuard::open(&target)?);
        }
        for ((relative, input), expected) in source.files.iter().zip(&index.files) {
            cancelled(flag)?;
            let target = payload.path().join(relative);
            let output = create_file(&target)?;
            let (bytes, hash) = digest(input, Some(&output), flag)?;
            drop(output);
            if bytes != expected.bytes
                || hash != expected.sha256
                || digest(&regular(&target, false)?, None, flag)? != (bytes, hash)
            {
                return Err(RESTORE_FAILED.into());
            }
        }
        // Reject additions/removals made to either source tree during copying;
        // existing source bytes are pinned and cannot be replaced or written.
        self.verify_backup_cancelled(profile, backup, flag)?;
        let actual = inventory(&payload, false, flag)?;
        if actual
            .files
            .iter()
            .map(|e| &e.0)
            .ne(index.files.iter().map(|e| &e.path))
            || actual
                .directories
                .iter()
                .map(|e| &e.0)
                .ne(index.directories.iter())
        {
            return Err(RESTORE_FAILED.into());
        }
        destination.verify()?;
        restored.verify()?;
        self.authorize(profile)?;
        self.verify()?;
        cancelled(flag)?;
        // The complete index is the last output. No existing file, including an
        // incomplete restoration, is overwritten or automatically removed.
        let mut completion = create_file(&path.join(INDEX))?;
        completion
            .write_all(&index_bytes)
            .and_then(|()| completion.sync_all())
            .map_err(|_| RESTORE_FAILED)?;
        drop(completion);
        let mut report = self.verify_backup_cancelled(profile, &restored, flag)?;
        if report.manifest_sha256 != expected_manifest {
            return Err(RESTORE_FAILED.into());
        }
        report.path = payload.path().to_owned();
        Ok(report)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn interrupted_output_is_never_validated_overwritten_or_cleaned() {
        let fixture = super::super::tests::Fixture::new();
        let project = fixture.project();
        let backup = project
            .create_backup(
                &fixture.profile,
                &fixture.destination(),
                &AtomicBool::new(false),
            )
            .unwrap();
        let interrupted = fixture.destination.join("vss-restore-interrupted");
        fs::create_dir(&interrupted).unwrap();
        fs::create_dir(interrupted.join(PAYLOAD)).unwrap();
        let evidence = interrupted.join(PAYLOAD).join("partial.bin");
        fs::write(&evidence, b"partial bytes must survive").unwrap();
        let pin = FolderGuard::open(&interrupted).unwrap();
        assert!(project.verify_backup(&fixture.profile, &pin).is_err());
        let restored = project
            .restore_backup(
                &fixture.profile,
                &FolderGuard::open(&backup.path).unwrap(),
                &fixture.destination(),
                &backup.manifest_sha256,
                &AtomicBool::new(false),
            )
            .unwrap();
        assert!(!restored.path.starts_with(&interrupted));
        assert_eq!(fs::read(evidence).unwrap(), b"partial bytes must survive");
        assert!(!interrupted.join(INDEX).exists());
    }

    #[test]
    fn restore_preserves_bytes_and_registration_but_does_not_adopt_the_copy() {
        let fixture = super::super::tests::Fixture::new();
        let mut project = fixture.project();
        project
            .create_work("恢复合成作品", &ids::new_id().unwrap())
            .unwrap();
        fs::write(fixture.root.join("恢复素材.bin"), b"source asset").unwrap();
        let backup = project
            .create_backup(
                &fixture.profile,
                &fixture.destination(),
                &AtomicBool::new(false),
            )
            .unwrap();
        let backup_guard = FolderGuard::open(&backup.path).unwrap();
        let original = fs::read(fixture.root.join(DATABASE)).unwrap();
        let registration = fs::read(
            fixture
                .profile
                .join(format!("{}.dev-project.json", project.id())),
        )
        .unwrap();
        let old_index = fs::read(backup.path.join(INDEX)).unwrap();
        let restored = project
            .restore_backup(
                &fixture.profile,
                &backup_guard,
                &fixture.destination(),
                &backup.manifest_sha256,
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_ne!(restored.path, fixture.root);
        assert_eq!(
            fs::read(restored.path.join("恢复素材.bin")).unwrap(),
            b"source asset"
        );
        assert_eq!(
            fs::read(restored.path.join(DATABASE)).unwrap(),
            fs::read(backup.path.join(PAYLOAD).join(DATABASE)).unwrap()
        );
        assert_eq!(fs::read(fixture.root.join(DATABASE)).unwrap(), original);
        assert_eq!(fs::read(backup.path.join(INDEX)).unwrap(), old_index);
        assert_eq!(
            fs::read(
                fixture
                    .profile
                    .join(format!("{}.dev-project.json", project.id()))
            )
            .unwrap(),
            registration
        );
        assert!(
            Project::open(
                &fixture.profile,
                FolderGuard::open(&restored.path).unwrap(),
                Some(project.id())
            )
            .is_err()
        );
        project
            .verify_backup(
                &fixture.profile,
                &FolderGuard::open(restored.path.parent().unwrap()).unwrap(),
            )
            .unwrap();
        let second = project
            .restore_backup(
                &fixture.profile,
                &backup_guard,
                &fixture.destination(),
                &backup.manifest_sha256,
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_ne!(restored.path, second.path);
    }

    #[test]
    fn restore_refuses_a_different_manifest_even_with_the_same_id_and_lengths() {
        let fixture = super::super::tests::Fixture::new();
        let project = fixture.project();
        fs::write(fixture.root.join("asset.bin"), b"original").unwrap();
        let flag = AtomicBool::new(false);
        let backup = project
            .create_backup(&fixture.profile, &fixture.destination(), &flag)
            .unwrap();
        let index_path = backup.path.join(INDEX);
        let mut index: Index = serde_json::from_slice(&fs::read(&index_path).unwrap()).unwrap();
        let entry = index
            .files
            .iter_mut()
            .find(|entry| entry.path == "asset.bin")
            .unwrap();
        fs::write(backup.path.join(PAYLOAD).join("asset.bin"), b"modified").unwrap();
        entry.sha256 = format!("{:x}", Sha256::digest(b"modified"));
        fs::write(&index_path, serde_json::to_vec_pretty(&index).unwrap()).unwrap();
        let bundle = FolderGuard::open(&backup.path).unwrap();
        let changed = project.verify_backup(&fixture.profile, &bundle).unwrap();
        assert_eq!(
            (changed.id, changed.files, changed.bytes),
            (backup.id, backup.files, backup.bytes)
        );
        assert_ne!(changed.manifest_sha256, backup.manifest_sha256);
        let before = fs::read_dir(&fixture.destination).unwrap().count();
        assert!(
            project
                .restore_backup(
                    &fixture.profile,
                    &bundle,
                    &fixture.destination(),
                    &backup.manifest_sha256,
                    &flag,
                )
                .is_err()
        );
        assert_eq!(fs::read_dir(&fixture.destination).unwrap().count(), before);
        assert_eq!(
            fs::read(fixture.root.join("asset.bin")).unwrap(),
            b"original"
        );
    }

    #[test]
    fn restore_rejects_cancellation_recursive_destination_and_corrupt_source() {
        let fixture = super::super::tests::Fixture::new();
        let project = fixture.project();
        let backup = project
            .create_backup(
                &fixture.profile,
                &fixture.destination(),
                &AtomicBool::new(false),
            )
            .unwrap();
        let guard = FolderGuard::open(&backup.path).unwrap();
        let before = fs::read_dir(&fixture.destination).unwrap().count();
        assert!(
            project
                .restore_backup(
                    &fixture.profile,
                    &guard,
                    &fixture.destination(),
                    &backup.manifest_sha256,
                    &AtomicBool::new(true)
                )
                .is_err()
        );
        assert!(
            project
                .restore_backup(
                    &fixture.profile,
                    &guard,
                    &guard,
                    &backup.manifest_sha256,
                    &AtomicBool::new(false)
                )
                .is_err()
        );
        assert!(
            project
                .restore_backup(
                    &fixture.profile,
                    &guard,
                    &FolderGuard::open(&fixture.root).unwrap(),
                    &backup.manifest_sha256,
                    &AtomicBool::new(false)
                )
                .is_err()
        );
        fs::write(backup.path.join(PAYLOAD).join("unlisted.bin"), b"preserve").unwrap();
        assert!(
            project
                .restore_backup(
                    &fixture.profile,
                    &guard,
                    &fixture.destination(),
                    &backup.manifest_sha256,
                    &AtomicBool::new(false)
                )
                .is_err()
        );
        assert_eq!(fs::read_dir(&fixture.destination).unwrap().count(), before);
        assert_eq!(
            fs::read(backup.path.join(PAYLOAD).join("unlisted.bin")).unwrap(),
            b"preserve"
        );
    }
}
