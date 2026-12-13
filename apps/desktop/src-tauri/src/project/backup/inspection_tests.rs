use super::*;
#[test]
fn independently_inspects_the_registered_copy_while_the_original_database_and_sidecars_are_faulted()
{
    let fixture = tests::Fixture::new();
    let mut project = fixture.project();
    let work = project
        .create_work("合成核验正文", &ids::new_id().unwrap())
        .unwrap();
    project
        .save_text(
            &work.document_id,
            work.revision,
            "保全🙂原文\r\n尾",
            &ids::new_id().unwrap(),
        )
        .unwrap();
    let report = project
        .create_backup(
            &fixture.profile,
            &fixture.destination(),
            &AtomicBool::new(false),
        )
        .unwrap();
    let id = project.id().to_owned();
    drop(project);
    let registration_path = fixture.profile.join(format!("{id}.dev-project.json"));
    let registration = fs::read(&registration_path).unwrap();
    let fault = fixture.root.join(DATABASE);
    fs::write(&fault, b"synthetic faulted original").unwrap();
    for suffix in ["-wal", "-shm", "-journal"] {
        fs::write(
            format!("{}{suffix}", fault.display()),
            format!("synthetic retained {suffix}"),
        )
        .unwrap()
    }
    let source_bytes = fs::read(&fault).unwrap();
    let folder = FolderGuard::open(&report.path).unwrap();
    let checked = verify_preservation(
        &folder,
        &id,
        Some(&report.manifest_sha256),
        &AtomicBool::new(false),
    )
    .unwrap();
    let reader = crate::recovery_read::Reader::new(&checked.db, &id).unwrap();
    let selection = crate::recovery_read::Selection {
        state: crate::recovery_read::State {
            target: crate::recovery_read::Target::Novel {
                work_id: work.id.clone(),
                document_id: work.document_id.clone(),
            },
            history_id: None,
        },
        unit_id: work.chapters[0].id.clone(),
    };
    assert_eq!(reader.text(&selection).unwrap().text, "保全🙂原文\r\n尾");
    assert!(
        OpenOptions::new()
            .write(true)
            .open(report.path.join("project").join(DATABASE))
            .is_err()
    );
    checked
        .revalidate(&folder, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(fs::read(&fault).unwrap(), source_bytes);
    assert_eq!(fs::read(&registration_path).unwrap(), registration);
    for suffix in ["-wal", "-shm", "-journal"] {
        assert_eq!(
            fs::read(format!("{}{suffix}", fault.display())).unwrap(),
            format!("synthetic retained {suffix}").as_bytes()
        )
    }
    assert!(
        verify_preservation(&folder, &id, Some(&"0".repeat(64)), &AtomicBool::new(false)).is_err()
    );
    assert!(
        verify_preservation(
            &folder,
            &ids::new_id().unwrap(),
            Some(&report.manifest_sha256),
            &AtomicBool::new(false)
        )
        .is_err()
    );
}
#[test]
fn copy_verification_is_repeatable_and_never_publishes_a_binding_or_repairs_missing_bytes() {
    let fixture = tests::Fixture::new();
    let project = fixture.project();
    let id = project.id().to_owned();
    let report = project
        .create_backup(
            &fixture.profile,
            &fixture.destination(),
            &AtomicBool::new(false),
        )
        .unwrap();
    drop(project);
    let folder = FolderGuard::open(&report.path).unwrap();
    let before = fs::read(report.path.join(INDEX)).unwrap();
    for _ in 0..2 {
        let checked = verify_preservation(
            &folder,
            &id,
            Some(&report.manifest_sha256),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(checked.report.manifest_sha256, report.manifest_sha256)
    }
    assert_eq!(fs::read(report.path.join(INDEX)).unwrap(), before);
    let registration = Binding::read(&fixture.profile, &id).unwrap();
    assert_eq!(registration.path, fixture.root);
    assert!(
        Binding::register(
            &fixture.profile,
            &report.path.join(PAYLOAD),
            &report.path.join(PAYLOAD).join(DATABASE),
            &id,
            "不可重绑"
        )
        .is_err()
    );
    fs::remove_file(report.path.join(PAYLOAD).join(MARKER)).unwrap();
    assert!(
        verify_preservation(
            &folder,
            &id,
            Some(&report.manifest_sha256),
            &AtomicBool::new(false)
        )
        .is_err()
    );
    assert!(!report.path.join(PAYLOAD).join(MARKER).exists());
    assert_eq!(
        Binding::read(&fixture.profile, &id).unwrap().path,
        fixture.root
    );
}
