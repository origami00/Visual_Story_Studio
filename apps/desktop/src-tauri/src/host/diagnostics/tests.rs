use super::*;
use crate::project::Project;
use std::path::PathBuf;

struct Fixture {
    profile: PathBuf,
    root: PathBuf,
    id: String,
    temp: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("bindings");
        let root = temp.path().join("工作区").join("长篇").join("合成项目");
        fs::create_dir(&profile).unwrap();
        fs::create_dir_all(&root).unwrap();
        let project =
            Project::create(&profile, FolderGuard::open(&root).unwrap(), "合成作品").unwrap();
        let id = project.id().to_owned();
        drop(project);
        Self {
            profile,
            root,
            id,
            temp,
        }
    }

    fn db(&self) -> PathBuf {
        self.root.join("data/project.sqlite3")
    }

    fn report(&self) -> Report {
        diagnose(&self.profile, &self.id).unwrap()
    }

    fn assert_withheld(&self, expected: Status) {
        let report = self.report();
        assert_eq!(report.status, expected);
        let json = serde_json::to_value(report).unwrap();
        for field in [
            "schemaVersion",
            "totalBytes",
            "databaseBytes",
            "fileCount",
            "skippedCount",
        ] {
            assert_eq!(json.get(field), Some(&serde_json::Value::Null));
        }
        assert!(!json.to_string().contains("合成项目"));
    }
}

#[test]
fn lists_all_native_bindings_without_opening_a_missing_project() {
    let f = Fixture::new();
    for _ in 0..21 {
        Binding::register(
            &f.profile,
            &f.root,
            &f.db(),
            &ids::new_id().unwrap(),
            "同名作品",
        )
        .unwrap();
    }
    fs::write(
        f.profile
            .join(format!("{}.dev-project.json", ids::new_id().unwrap())),
        "bad",
    )
    .unwrap();
    fs::rename(&f.root, f.temp.path().join("moved")).unwrap();
    let registry = registered(&f.profile).unwrap();
    assert_eq!(registry.projects.len(), 22);
    assert_eq!(registry.invalid_count, 1);
    assert!(
        registry
            .projects
            .iter()
            .any(|p| p.id == f.id && p.path == f.root)
    );
    let json = serde_json::to_value(registry).unwrap();
    assert_eq!(json["invalidCount"], 1);
    assert!(json["projects"][0].get("actor").is_none());
    f.assert_withheld(Status::Missing);
    assert!(!f.root.exists());
    assert!(diagnose(&f.profile, "../invalid").is_err());
    assert!(diagnose(&f.profile, &ids::new_id().unwrap()).is_err());
}

#[test]
fn distinguishes_a_moved_grandparent_from_an_existing_unusable_ancestor() {
    let f = Fixture::new();
    let workspace = f.temp.path().join("工作区");
    fs::rename(&workspace, f.temp.path().join("moved")).unwrap();
    f.assert_withheld(Status::Missing);
    assert!(!workspace.exists());

    // A non-directory now occupies the old name. Never probe beneath it.
    fs::write(&workspace, b"unrelated").unwrap();
    f.assert_withheld(Status::Inaccessible);
    assert_eq!(fs::read(&workspace).unwrap(), b"unrelated");
}

#[test]
fn reports_logical_size_without_copying_contents_or_following_hard_links() {
    let f = Fixture::new();
    let before = fs::read(f.db()).unwrap();
    let original = f.report();
    assert_eq!(original.status, Status::Ok);
    assert_eq!(original.database_bytes, Some(before.len() as u64));
    assert_eq!(
        original.schema_version,
        Some(vss_migration_runner::DESKTOP_MAXIMUM_SCHEMA)
    );
    let sub = f.root.join("额外目录");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("sample.txt"), b"synthetic").unwrap();
    let outside = f.temp.path().join("outside.txt");
    fs::write(&outside, b"external data").unwrap();
    fs::hard_link(outside, sub.join("alias.txt")).unwrap();
    let measured = f.report();
    assert_eq!(measured.status, Status::Partial);
    assert_eq!(
        measured.total_bytes,
        Some(original.total_bytes.unwrap() + 9)
    );
    assert_eq!(measured.file_count, Some(original.file_count.unwrap() + 1));
    assert_eq!(measured.skipped_count, Some(1));
    assert!(!measured.truncated);
    assert!(
        !serde_json::to_string(&measured)
            .unwrap()
            .contains("synthetic")
    );
    assert_eq!(before, fs::read(f.db()).unwrap());
}

#[test]
fn rejects_copied_database_foreign_package_and_unresolved_journal() {
    let f = Fixture::new();
    let original = f.temp.path().join("original");
    fs::rename(f.db(), &original).unwrap();
    fs::copy(&original, f.db()).unwrap();
    f.assert_withheld(Status::IdentityMismatch);
    fs::remove_file(f.db()).unwrap();
    fs::rename(original, f.db()).unwrap();
    let foreign = f.root.join("project.vss.json");
    fs::write(&foreign, b"managed").unwrap();
    f.assert_withheld(Status::InvalidPackage);
    fs::remove_file(foreign).unwrap();
    let journal = f.root.join("data/project.sqlite3-journal");
    fs::write(&journal, b"evidence").unwrap();
    f.assert_withheld(Status::VerificationFailed);
    assert_eq!(fs::read(&journal).unwrap(), b"evidence");
    fs::remove_file(journal).unwrap();
    fs::write(f.root.join("project.vss-dev.json"), b"{}").unwrap();
    f.assert_withheld(Status::InvalidPackage);
}

#[test]
fn stops_at_the_depth_limit_and_never_counts_a_hidden_subtree() {
    let f = Fixture::new();
    let before = f.report();
    let mut path = f.root.clone();
    for _ in 0..=MAX_DEPTH {
        path.push("d");
        fs::create_dir(&path).unwrap();
    }
    fs::write(path.join("beyond.txt"), b"not counted").unwrap();
    let report = f.report();
    assert_eq!(report.status, Status::Partial);
    assert!(report.truncated);
    assert_eq!(report.skipped_count, Some(1));
    assert_eq!(report.total_bytes, before.total_bytes);
    assert_eq!(report.file_count, before.file_count);
}
