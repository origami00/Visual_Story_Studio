use rusqlite::{Connection, params, types::Value};

use super::*;

const PROJECT: &str = "d62821a1-e985-4fec-ba17-9dd73d95fc42";
const WAL_NAME: &str = "WAL-only Project title";
const SNAPSHOT: &str = "{ \"z\": [ 2,  1 ], \"a\": \"雪\" }\n";

const TABLES: [(&str, &str); 15] = [
    ("projects", "id"),
    ("works", "id"),
    ("structure_templates", "id"),
    ("structure_levels", "id"),
    ("story_nodes", "id"),
    ("content_variants", "id"),
    ("variant_relations", "id"),
    ("content_block_types", "type_key"),
    ("documents", "id"),
    ("content_blocks", "id"),
    ("content_variant_items", "id"),
    ("content_block_relations", "id"),
    ("document_node_links", "id"),
    ("document_sections", "id"),
    ("document_items", "id"),
];

fn legacy_path(fixture: &Fixture, name: &str) -> PathBuf {
    let parent = fixture.scope.path().join("legacy");
    fs::create_dir_all(&parent).unwrap();
    parent.join(name)
}

fn request<'a>(fixture: &Fixture, path: &'a Path) -> Fixed001Source<'a> {
    Fixed001Source {
        database: path,
        provenance: "Generated from fixed 001 in exclusive Windows Temp",
        target_environment: fixture.application.environment,
        target_environment_reason: "Selected isolated test environment",
    }
}

fn baseline(db: &Connection) {
    db.execute_batch(crate::MIGRATIONS[0].sql).unwrap();
    db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES (?1,'Legacy Project',11,13)",
        [PROJECT],
    )
    .unwrap();
    db.execute(
        "INSERT INTO works(id,project_id,name,work_type,created_at,updated_at) VALUES ('work',?1,'人间','screenplay',17,19)",
        [PROJECT],
    ).unwrap();
    db.execute(
        "INSERT INTO structure_templates(id,project_id,name,description,created_at,updated_at) VALUES ('template',?1,'Acts','Hierarchy',21,23)",
        [PROJECT],
    ).unwrap();
    db.execute_batch("
        INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at)
          VALUES ('opening','template',0,'Act',1,2),('scene','template',1,'Scene',3,4);
        INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at)
          VALUES ('root','work','template','opening','Opening',49,7,8);
        INSERT INTO story_nodes(id,work_id,template_id,level_id,parent_id,title,sort_order,created_at,updated_at)
          VALUES ('child','work','template','scene','root','Scene',71,9,10);
        INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at,deleted_at)
          VALUES ('deleted','work','template','opening','Deleted',49,29,31,37);
        INSERT INTO content_variants(id,node_id,name,created_at,updated_at)
          VALUES ('draft','child','Draft',33,34),('reference','child','Reference',35,36);
        INSERT INTO variant_relations(id,source_variant_id,target_variant_id,relation_type,created_at)
          VALUES ('variant-edge','reference','draft','derived_from',61);
        INSERT INTO content_block_types(type_key,display_name,is_container,created_at,updated_at)
          VALUES ('group','Group',1,61,62),('line','Line',0,63,64);
        INSERT INTO documents(id,work_id,title,created_at,updated_at)
          VALUES ('document','work','Letter',71,73);
        INSERT INTO content_blocks(id,origin_variant_id,owner_variant_id,block_type,content_json,created_at,updated_at)
          VALUES ('container','draft','draft','group','{}',75,77),
                 ('text','draft','draft','line','{ \"text\": \"原文\" }',79,80);
        INSERT INTO content_blocks(id,origin_document_id,owner_document_id,block_type,content_json,created_at,updated_at)
          VALUES ('standalone','document','document','line','{}',81,83);
        INSERT INTO content_variant_items(id,variant_id,content_block_id,inclusion_mode,created_at,updated_at)
          VALUES ('root-use','draft','container','owned',91,93),('reference-use','reference','text','reference',95,97);
        INSERT INTO content_variant_items(id,variant_id,content_block_id,parent_item_id,sort_order,inclusion_mode,created_at,updated_at)
          VALUES ('leaf-use','draft','text','root-use',23,'owned',99,101);
        INSERT INTO content_block_relations(id,source_block_id,target_block_id,relation_type,operation_group_id,created_at)
          VALUES ('block-edge','text','container','copied_from','group',103);
        INSERT INTO document_node_links(id,document_id,node_id,content_variant_id,created_at,updated_at)
          VALUES ('link','document','child','draft',107,109);
        INSERT INTO document_sections(id,document_id,title,created_at,updated_at)
          VALUES ('root-section','document','Top',111,113);
        INSERT INTO document_sections(id,document_id,parent_section_id,title,created_at,updated_at)
          VALUES ('child-section','document','root-section','Nested',115,117);
        INSERT INTO document_items(id,document_id,section_id,item_type,variant_id,content_variant_item_id,document_node_link_id,sort_order,created_at,updated_at)
          VALUES ('first-use','document','child-section','variant_content','draft','leaf-use','link',31,119,121),
                 ('repeat-use','document','child-section','variant_content','draft','leaf-use','link',47,123,125);
        INSERT INTO document_items(id,document_id,item_type,standalone_content_block_id,created_at,updated_at)
          VALUES ('standalone-use','document','standalone_content','standalone',127,129);
    ").unwrap();
    for (i, (id, checkpoint, entity_type, entity_id, txn)) in [
        ("r-init", "initial", "project", PROJECT, None),
        ("r-manual", "manual", "document", "document", Some("txn-2")),
        ("r-milestone", "milestone", "work", "work", Some("txn-3")),
        ("r-pre", "pre_migration", "story_node", "deleted", None),
        (
            "r-recover",
            "recovery",
            "content_variant",
            "draft",
            Some("txn-5"),
        ),
        ("r-release", "release", "content_variant", "draft", None),
    ]
    .iter()
    .enumerate()
    {
        db.execute(
            "INSERT INTO revisions VALUES(?1,?2,?3,?4,?5,?6,' original summary ',?7,'operator',?8)",
            params![
                id,
                entity_type,
                entity_id,
                i as i64 + 1,
                txn,
                checkpoint,
                SNAPSHOT,
                i as i64 + 301
            ],
        )
        .unwrap();
    }
}

fn inventory(source: &Path) -> [Option<Vec<u8>>; 5] {
    let parent = source.parent().unwrap();
    let name = source.file_name().unwrap().to_str().unwrap();
    [
        source.to_path_buf(),
        parent.join(format!("{name}-wal")),
        parent.join(format!("{name}-shm")),
        parent.join(format!("{name}-journal")),
        parent.join(PROJECT_LOCK),
    ]
    .map(|path| match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => panic!("source inventory read failed: {error}"),
    })
}

fn fixture_registry_counts(fixture: &Fixture) -> (i64, i64) {
    Connection::open(fixture.projects().join(REGISTRY))
        .unwrap()
        .query_row(
            "SELECT (SELECT count(*) FROM new_intents),(SELECT count(*) FROM active_binding)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
}

fn verify_inventory(path: &Path, original: &[Option<Vec<u8>>; 5]) {
    assert_eq!(
        &inventory(path),
        original,
        "source DB, WAL, SHM, journal and lock"
    );
    eprintln!(
        "D4 byte inventory {:?}",
        original
            .iter()
            .map(|file| file
                .as_ref()
                .map(|bytes| (bytes.len(), crate::lineage::sha256(bytes))))
            .collect::<Vec<_>>()
    );
}

fn row_values(db: &Connection, query: &str) -> Vec<Vec<Value>> {
    let mut statement = db.prepare(query).unwrap();
    let width = statement.column_count();
    statement
        .query_map([], |row| (0..width).map(|column| row.get(column)).collect())
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn start_intake_child(fixture: &Fixture, mode: &str, operation: Option<&str>) -> ExitStatus {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "windows_host::tests::intake_tests::intake_child",
            "--nocapture",
        ])
        .env("VSS_D4_CHILD_ROOT", fixture.scope.path())
        .env("VSS_D4_CHILD_MODE", mode);
    if let Some(operation) = operation {
        command
            .env("VSS_D4_CHILD_OPERATION", operation)
            .env("VSS_D3_CRASH_BOUNDARY", mode);
    }
    command.status().unwrap()
}

#[test]
fn intake_child() {
    let Some(root) = env::var_os("VSS_D4_CHILD_ROOT") else {
        return;
    };
    let root = Path::new(&root);
    let path = root.join("legacy").join("source.sqlite");
    let _owner = FixtureOwner::install();
    let _cloud = native_files::fixture_cloud::Scope::bind(root);
    let mode = env::var("VSS_D4_CHILD_MODE").unwrap();
    // Establish the child write target with the same ordinary-file restrictions
    // as the host. Holding this pin also prevents fixture replacement.
    let owner = setup::user_sid().unwrap();
    let (parent, _directories) =
        native_files::pin_known_parent(path.parent().unwrap(), &owner).unwrap();
    let path = parent.join("source.sqlite");
    let _source = Pin::file(&path, &owner).unwrap();
    if mode == "wal" {
        let db = Connection::open(path).unwrap();
        assert_eq!(
            db.query_row("PRAGMA journal_mode=WAL", [], |row| row.get::<_, String>(0))
                .unwrap(),
            "wal"
        );
        db.execute_batch("PRAGMA wal_autocheckpoint=0; PRAGMA synchronous=FULL;")
            .unwrap();
        db.execute("UPDATE projects SET name=?1", [WAL_NAME])
            .unwrap();
        assert!(db.is_autocommit());
        std::process::exit(94);
    }
    if mode == "hot" {
        let db = Connection::open(path).unwrap();
        db.execute_batch(
            "
            PRAGMA cache_size=1;
            PRAGMA cache_spill=ON;
            PRAGMA synchronous=FULL;
            BEGIN IMMEDIATE;
            UPDATE content_blocks SET content_json=printf('{\"pad\": \"%100000s\"}', 'x');
            UPDATE projects SET name='Uncommitted';
        ",
        )
        .unwrap();
        assert!(!db.is_autocommit());
        std::process::exit(95);
    }
    let host = synthetic_host(
        root,
        Application {
            environment: Environment::Production,
        },
    );
    let request = Fixed001Source {
        database: &root.join("legacy").join("source.sqlite"),
        provenance: "D4 crash test",
        target_environment: Environment::Production,
        target_environment_reason: "isolated registry",
    };
    host.import_fixed_001(
        &env::var("VSS_D4_CHILD_OPERATION").unwrap(),
        "imported",
        request,
    )
    .unwrap();
    panic!("D4 child should exit at {mode}");
}

#[test]
fn fixed_001_reconciles_every_table_and_preserves_offline_file_sets() {
    for mode in ["delete", "persist", "wal"] {
        let fixture = Fixture::new(Environment::Production);
        let host = fixture.initialize();
        let path = legacy_path(&fixture, "source.sqlite");
        let db = Connection::open(&path).unwrap();
        if mode == "persist" {
            assert_eq!(
                db.query_row("PRAGMA journal_mode=PERSIST", [], |row| row
                    .get::<_, String>(0))
                    .unwrap(),
                "persist"
            );
        }
        baseline(&db);
        db.close().unwrap();
        if mode == "wal" {
            assert_eq!(start_intake_child(&fixture, "wal", None).code(), Some(94));
        }
        let original = inventory(&path);
        assert_eq!(original[1].is_some(), mode == "wal");
        assert_eq!(original[2].is_some(), mode == "wal");
        assert_eq!(original[3].is_some(), mode == "persist");
        assert!(original[4].is_none());
        let id = new_operation_id().unwrap();
        let receipt = host
            .import_fixed_001(&id, "imported", request(&fixture, &path))
            .unwrap();
        verify_inventory(&path, &original);
        assert_eq!(receipt.project_id, PROJECT);
        assert_eq!(
            host.read_project(&receipt.registration_id, 1).unwrap().name,
            if mode == "wal" {
                WAL_NAME
            } else {
                "Legacy Project"
            }
        );
        assert_eq!(
            host.recover_fixed_001_import(&id, false).unwrap(),
            NewRecovery::Committed(receipt)
        );
        assert!(host.recover_new(&id, true).is_err());
        assert_eq!(fixture_registry_counts(&fixture), (1, 1));

        let output = fixture.packages().join("imported");
        let final_db = Connection::open(output.join(DATABASE)).unwrap();
        let pair = output
            .join("backups/pre-migration")
            .read_dir()
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let backup = Connection::open(pair.join("database.sqlite")).unwrap();
        let reference = Connection::open_in_memory().unwrap();
        baseline(&reference);
        if mode == "wal" {
            reference
                .execute("UPDATE projects SET name=?1", [WAL_NAME])
                .unwrap();
        }
        for (table, key) in TABLES {
            let query = format!("SELECT * FROM {table} ORDER BY {key}");
            let expected = row_values(&reference, &query);
            let ids: Vec<_> = expected.iter().map(|row| &row[0]).collect();
            assert!(!ids.is_empty(), "fixture must exercise {table}");
            assert_eq!(row_values(&backup, &query), expected, "backup {table}");
            assert_eq!(row_values(&final_db, &query), expected, "final {table}");
            eprintln!("D4 {mode} {table} {} {ids:?}", ids.len());
        }
        assert_eq!(
            row_values(&backup, "SELECT * FROM revisions ORDER BY id"),
            row_values(&reference, "SELECT * FROM revisions ORDER BY id")
        );
        let hash = crate::lineage::sha256(SNAPSHOT.as_bytes());
        let expected_revisions: Vec<_> = [
            (
                "r-init",
                "project",
                PROJECT,
                1,
                "legacy:r-init",
                "initial",
                301,
            ),
            (
                "r-manual", "document", "document", 2, "txn-2", "manual", 302,
            ),
            ("r-milestone", "work", "work", 3, "txn-3", "milestone", 303),
            (
                "r-pre",
                "story_node",
                "deleted",
                4,
                "legacy:r-pre",
                "pre_restore",
                304,
            ),
            (
                "r-recover",
                "content_variant",
                "draft",
                5,
                "txn-5",
                "post_restore",
                305,
            ),
            (
                "r-release",
                "content_variant",
                "draft",
                6,
                "legacy:r-release",
                "milestone",
                306,
            ),
        ]
        .into_iter()
        .map(|(id, kind, target, number, txn, kind_after, created)| {
            vec![
                text(id),
                text("production"),
                text(PROJECT),
                text(kind),
                text(target),
                Value::Integer(number),
                Value::Null,
                text(txn),
                text(kind_after),
                text(" original summary "),
                text("entity"),
                Value::Integer(1),
                text(SNAPSHOT),
                Value::Null,
                text(&hash),
                text("verified"),
                text("operator"),
                Value::Integer(created),
            ]
        })
        .collect();
        assert_eq!(
            row_values(
                &final_db,
                "SELECT * FROM revisions ORDER BY revision_number"
            ),
            expected_revisions
        );
        eprintln!(
            "D4 {mode} revisions 6 IDs r-init/r-manual/r-milestone/r-pre/r-recover/r-release"
        );
        assert_eq!(
            row_values(
                &final_db,
                "SELECT * FROM revision_subjects ORDER BY subject_type,subject_id"
            ),
            [
                subject("content_variant", "draft", true, "active", 33, 34),
                subject("content_variant", "reference", true, "active", 35, 36),
                subject("document", "document", true, "active", 71, 73),
                subject("project", PROJECT, false, "active", 11, 13),
                subject("story_node", "child", true, "active", 9, 10),
                subject("story_node", "deleted", true, "deleted", 29, 31),
                subject("story_node", "root", true, "active", 7, 8),
                subject("work", "work", true, "active", 17, 19),
            ]
        );
        for table in [
            "edit_sessions",
            "edit_operations",
            "save_checkpoints",
            "command_receipts",
        ] {
            assert!(row_values(&final_db, &format!("SELECT * FROM {table}")).is_empty());
        }
        assert_eq!(
            row_values(
                &final_db,
                "SELECT version FROM schema_migrations ORDER BY version"
            ),
            [
                vec![Value::Integer(1)],
                vec![Value::Integer(2)],
                vec![Value::Integer(3)],
                vec![Value::Integer(4)]
            ]
        );
        drop(final_db);
        let target_bytes = fs::read(output.join(DATABASE)).unwrap();
        assert!(
            host.import_fixed_001(&id, "imported", request(&fixture, &path))
                .is_err()
        );
        assert!(
            host.import_fixed_001(
                &new_operation_id().unwrap(),
                "duplicate",
                request(&fixture, &path)
            )
            .is_err()
        );
        assert!(!fixture.packages().join("duplicate").exists());
        assert_eq!(fs::read(output.join(DATABASE)).unwrap(), target_bytes);
        assert_eq!(fixture_registry_counts(&fixture), (1, 1));
        verify_inventory(&path, &original);
    }
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn subject(
    kind: &str,
    id: &str,
    scoped: bool,
    state: &str,
    created: i64,
    updated: i64,
) -> Vec<Value> {
    vec![
        text(kind),
        text(id),
        if scoped { text(PROJECT) } else { Value::Null },
        text(state),
        Value::Integer(created),
        Value::Integer(updated),
    ]
}

#[test]
fn fixed_001_refuses_inexact_or_unmappable_profiles_without_activation() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    for (name, mutate, code) in [
        ("app", "PRAGMA application_id=0x56535003", IDENTITY),
        ("v1", "PRAGMA user_version=1", IDENTITY),
        (
            "no-registry",
            "DROP TABLE schema_migrations",
            ErrorCode::MigrationSchemaMismatch,
        ),
        (
            "registered",
            "INSERT INTO schema_migrations VALUES(1,'migration','hash',1,'applied',NULL,NULL)",
            IDENTITY,
        ),
        (
            "constraint",
            "DROP TABLE schema_migrations; CREATE TABLE schema_migrations(version INTEGER PRIMARY KEY, migration_name TEXT NOT NULL, checksum TEXT NOT NULL, applied_at INTEGER NOT NULL, execution_state TEXT NOT NULL, app_version TEXT, notes TEXT)",
            ErrorCode::MigrationSchemaMismatch,
        ),
        (
            "extra-object",
            "CREATE VIEW extra AS SELECT * FROM projects",
            ErrorCode::MigrationSchemaMismatch,
        ),
        ("stats", "ANALYZE", ErrorCode::MigrationSchemaMismatch),
        (
            "no-work",
            "INSERT INTO documents(id,title,created_at,updated_at) VALUES ('unbound','Unbound',1,2)",
            ErrorCode::DocumentWorkScopeInvalid,
        ),
        (
            "asset",
            "UPDATE story_nodes SET cover_asset_id='unexplained' WHERE id='deleted'",
            IDENTITY,
        ),
        (
            "two-projects",
            "INSERT INTO projects VALUES ('another','Other',1,2,3)",
            IDENTITY,
        ),
        (
            "not-bindable",
            "PRAGMA foreign_keys=OFF; UPDATE projects SET id='legacy-project'",
            IDENTITY,
        ),
        (
            "no-subject",
            "INSERT INTO revisions VALUES('unmapped','story_node','no-node',1,NULL,'manual',NULL,'{}','user',2)",
            ErrorCode::DocumentWorkScopeInvalid,
        ),
    ] {
        let path = legacy_path(&fixture, &format!("{name}.sqlite"));
        let db = Connection::open(&path).unwrap();
        baseline(&db);
        db.execute_batch(mutate).unwrap();
        db.close().unwrap();
        let original = inventory(&path);
        let id = new_operation_id().unwrap();
        let error = host
            .import_fixed_001(&id, name, request(&fixture, &path))
            .unwrap_err();
        assert_eq!(error.code, code, "{name}: {error}");
        verify_inventory(&path, &original);
        assert!(!fixture.packages().join(name).exists());
        assert!(host.recover_fixed_001_import(&id, true).is_err());
        assert_eq!(fixture_registry_counts(&fixture), (0, 0));
    }
}

#[test]
fn actual_unregistered_versions_2_and_3_are_refused() {
    let fixture = Fixture::new(Environment::Staging);
    let host = fixture.initialize();
    for (version, name) in [(2, "schema-two"), (3, "schema-three")] {
        let path = legacy_path(&fixture, name);
        let db = Connection::open(&path).unwrap();
        baseline(&db);
        db.execute_batch("
            CREATE TEMP TABLE vss_migration_context(singleton INTEGER PRIMARY KEY, environment_id TEXT NOT NULL);
            INSERT INTO vss_migration_context VALUES(1,'staging');
        ").unwrap();
        db.execute_batch(crate::MIGRATIONS[1].sql).unwrap();
        if version == 3 {
            db.execute_batch(crate::MIGRATIONS[2].sql).unwrap();
        }
        db.pragma_update(None, "user_version", version).unwrap();
        db.close().unwrap();
        let original = inventory(&path);
        let id = new_operation_id().unwrap();
        assert_eq!(
            host.import_fixed_001(&id, name, request(&fixture, &path))
                .unwrap_err()
                .code,
            IDENTITY
        );
        verify_inventory(&path, &original);
        assert_eq!(fixture_registry_counts(&fixture), (0, 0));
        assert!(!fixture.packages().join(name).exists());
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "user_version", 0).unwrap();
        db.close().unwrap();
        let original = inventory(&path);
        assert_eq!(
            host.import_fixed_001(&id, name, request(&fixture, &path))
                .unwrap_err()
                .code,
            ErrorCode::MigrationSchemaMismatch
        );
        verify_inventory(&path, &original);
        assert_eq!(fixture_registry_counts(&fixture), (0, 0));
    }
}

#[test]
fn unsafe_source_locations_and_wrong_environment_are_refused() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let path = legacy_path(&fixture, "source.sqlite");
    let db = Connection::open(&path).unwrap();
    baseline(&db);
    db.close().unwrap();
    let original = inventory(&path);
    let id = new_operation_id().unwrap();
    let mut wrong_environment = request(&fixture, &path);
    wrong_environment.target_environment = Environment::Production;
    assert_eq!(
        host.import_fixed_001(&id, "different", wrong_environment)
            .unwrap_err()
            .code,
        IDENTITY
    );
    let dot = path.parent().unwrap().join(".").join("source.sqlite");
    let device = path.canonicalize().unwrap();
    for invalid in [dot, device] {
        assert!(
            host.import_fixed_001(&id, "unsafe", request(&fixture, &invalid))
                .is_err()
        );
    }
    let hard = legacy_path(&fixture, "hardlink.sqlite");
    fs::hard_link(&path, &hard).unwrap();
    assert_eq!(
        host.import_fixed_001(&id, "hard", request(&fixture, &path))
            .unwrap_err()
            .code,
        PATH
    );
    fs::remove_file(hard).unwrap();
    let stream = legacy_path(&fixture, "source.sqlite:unexpected");
    fs::write(&stream, b"stream").unwrap();
    assert_eq!(
        host.import_fixed_001(&id, "stream", request(&fixture, &path))
            .unwrap_err()
            .code,
        PATH
    );
    assert_eq!(fs::read(&stream).unwrap(), b"stream");
    fs::remove_file(stream).unwrap();
    let sibling = fixture
        .scope
        .path()
        .join("VisualStoryStudio/com.visualstorystudio.desktop.staging");
    fs::create_dir_all(&sibling).unwrap();
    let other_environment = sibling.join("legacy.sqlite");
    fs::copy(&path, &other_environment).unwrap();
    assert_eq!(
        host.import_fixed_001(&id, "other", request(&fixture, &other_environment))
            .unwrap_err()
            .code,
        IDENTITY
    );
    assert_eq!(fixture_registry_counts(&fixture), (0, 0));
    verify_inventory(&path, &original);
}

#[test]
fn fixed_001_keeps_real_hot_journal_and_refuses_recovery() {
    let fixture = Fixture::new(Environment::Production);
    let host = fixture.initialize();
    let path = legacy_path(&fixture, "source.sqlite");
    let db = Connection::open(&path).unwrap();
    baseline(&db);
    db.close().unwrap();
    assert_eq!(start_intake_child(&fixture, "hot", None).code(), Some(95));
    let before = inventory(&path);
    let journal = before[3].as_ref().expect("child left source hot journal");
    assert!(journal.len() > 512);
    assert_eq!(
        &journal[..8],
        &[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]
    );
    let error = host
        .import_fixed_001(
            &new_operation_id().unwrap(),
            "hot",
            request(&fixture, &path),
        )
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::DatabaseRecoveryRequired);
    verify_inventory(&path, &before);
    assert_eq!(fixture_registry_counts(&fixture), (0, 0));
    assert!(fixture.packages().read_dir().unwrap().next().is_none());
}

#[test]
fn fixed_001_keeps_failed_stage_and_does_not_replay_as_new() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let path = legacy_path(&fixture, "source.sqlite");
    let db = Connection::open(&path).unwrap();
    baseline(&db);
    db.execute_batch(
        "
        UPDATE story_nodes SET deleted_at=401 WHERE id='child';
        UPDATE story_nodes SET deleted_at=402 WHERE id='root';
    ",
    )
    .unwrap();
    db.close().unwrap();
    let original = inventory(&path);
    let id = new_operation_id().unwrap();
    let error = host
        .import_fixed_001(&id, "failed", request(&fixture, &path))
        .unwrap_err();
    assert_eq!(error.code, SQL);
    assert!(error.detail.contains("story_nodes child"));
    let stage = fixture.packages().join(format!(".import-{id}"));
    let held = fs::read(stage.join(DATABASE)).unwrap();
    assert_eq!(
        host.recover_fixed_001_import(&id, true).unwrap(),
        NewRecovery::PausedBeforePublication
    );
    assert!(host.recover_new(&id, true).is_err());
    assert!(
        host.import_fixed_001(&id, "failed", request(&fixture, &path))
            .is_err()
    );
    assert_eq!(fs::read(stage.join(DATABASE)).unwrap(), held);
    assert!(!fixture.packages().join("failed").exists());
    assert_eq!(fixture_registry_counts(&fixture), (1, 0));
    verify_inventory(&path, &original);
}

#[test]
fn offline_rejects_unconfirmed_sidecars_and_an_open_writer() {
    let fixture = Fixture::new(Environment::Production);
    let host = fixture.initialize();
    let path = legacy_path(&fixture, "source.sqlite");
    let db = Connection::open(&path).unwrap();
    baseline(&db);
    let before = inventory(&path);
    assert!(
        host.import_fixed_001(
            &new_operation_id().unwrap(),
            "live",
            request(&fixture, &path)
        )
        .is_err()
    );
    verify_inventory(&path, &before);
    db.close().unwrap();
    let journal = legacy_path(&fixture, "source.sqlite-journal");
    fs::write(&journal, [7; 1024]).unwrap();
    let before = inventory(&path);
    assert_eq!(
        host.import_fixed_001(
            &new_operation_id().unwrap(),
            "journal",
            request(&fixture, &path)
        )
        .unwrap_err()
        .code,
        ErrorCode::DatabaseRecoveryRequired
    );
    verify_inventory(&path, &before);
    fs::remove_file(journal).unwrap();
    assert_eq!(start_intake_child(&fixture, "wal", None).code(), Some(94));
    let wal = legacy_path(&fixture, "source.sqlite-wal");
    let mut bytes = fs::read(&wal).unwrap();
    let frame = 24 + u32::from_be_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let mut invalid_tail = bytes[bytes.len() - frame..].to_vec();
    invalid_tail[24] ^= 1;
    bytes.extend(invalid_tail);
    fs::write(wal, bytes).unwrap();
    let before = inventory(&path);
    assert_eq!(
        host.import_fixed_001(
            &new_operation_id().unwrap(),
            "wal",
            request(&fixture, &path)
        )
        .unwrap_err()
        .code,
        ErrorCode::DatabaseRecoveryRequired
    );
    verify_inventory(&path, &before);
    assert_eq!(fixture_registry_counts(&fixture), (0, 0));
    assert!(fixture.packages().read_dir().unwrap().next().is_none());
}

#[test]
fn fixed_001_recovery_requires_intake_evidence_and_reconciles_published_target() {
    for mode in ["intent", "published", "missing-intake", "wrong-data"] {
        let fixture = Fixture::new(Environment::Production);
        let host = fixture.initialize();
        let path = legacy_path(&fixture, "source.sqlite");
        let db = Connection::open(&path).unwrap();
        baseline(&db);
        db.close().unwrap();
        let original = inventory(&path);
        let id = new_operation_id().unwrap();
        let crash = if mode == "intent" { mode } else { "published" };
        assert_eq!(
            start_intake_child(&fixture, crash, Some(&id)).code(),
            Some(93)
        );
        assert!(host.recover_new(&id, true).is_err());
        assert_eq!(fixture_registry_counts(&fixture), (1, 0));
        let published = fixture.packages().join("imported");
        match mode {
            "intent" => {
                assert_eq!(
                    host.recover_fixed_001_import(&id, true).unwrap(),
                    NewRecovery::PausedBeforePublication
                );
                assert!(!published.exists());
            }
            "published" => {
                assert_eq!(
                    host.recover_fixed_001_import(&id, false).unwrap(),
                    NewRecovery::PublishedAwaitingActivation
                );
                assert!(matches!(
                    host.recover_fixed_001_import(&id, true).unwrap(),
                    NewRecovery::Committed(_)
                ));
            }
            "missing-intake" => {
                let registry_db = Connection::open(fixture.projects().join(REGISTRY)).unwrap();
                registry_db.execute("UPDATE new_intents SET intent=CAST(json_remove(CAST(intent AS TEXT),'$.intake') AS BLOB)", []).unwrap();
                assert!(host.recover_new(&id, true).is_err());
                assert!(host.recover_fixed_001_import(&id, true).is_err());
                assert!(published.exists());
                assert_eq!(fixture_registry_counts(&fixture), (1, 0));
            }
            "wrong-data" => {
                let db = Connection::open(published.join(DATABASE)).unwrap();
                db.execute(
                    "UPDATE document_items SET updated_at=10001 WHERE id='repeat-use'",
                    [],
                )
                .unwrap();
                db.close().unwrap();
                let error = host.recover_fixed_001_import(&id, true).unwrap_err();
                assert_eq!(error.code, ErrorCode::MigrationIntegrityFailed);
                assert!(error.detail.contains("document_items"));
                assert!(published.exists());
                assert_eq!(fixture_registry_counts(&fixture), (1, 0));
            }
            _ => unreachable!(),
        }
        verify_inventory(&path, &original);
    }
}

#[test]
fn d4_product_preflight_precedes_source_and_registry_access() {
    let fixture = Fixture::new(Environment::Production);
    let mut host = fixture.initialize();
    let source = legacy_path(&fixture, "missing.sqlite");
    let registry = fixture.projects().join(REGISTRY);
    let before = fs::read(&registry).unwrap();
    host.release.version = Version::new(0, 0, 9);
    let error = host
        .import_fixed_001(
            &new_operation_id().unwrap(),
            "preflight",
            request(&fixture, &source),
        )
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::MigrationContextInvalid);
    assert_eq!(fs::read(registry).unwrap(), before);
    assert!(fixture.packages().read_dir().unwrap().next().is_none());
    assert_eq!(inventory(&source), [None, None, None, None, None]);
}

#[test]
fn pre_d4_intent_blob_keeps_exact_roundtrip_and_recovery() {
    let fixture = Fixture::new(Environment::Production);
    let host = fixture.initialize();
    let id = new_operation_id().unwrap();
    assert_eq!(fixture.child("intent", &id).code(), Some(93));
    let db = Connection::open(fixture.projects().join(REGISTRY)).unwrap();
    let raw: Vec<u8> = db
        .query_row("SELECT intent FROM new_intents", [], |row| row.get(0))
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    assert!(json.get("intake").is_none());
    assert_eq!(serialize(&parse::<Intent>(&raw).unwrap()).unwrap(), raw);
    drop(db);
    assert!(host.recover_fixed_001_import(&id, true).is_err());
    assert!(matches!(
        host.recover_new(&id, true).unwrap(),
        NewRecovery::Committed(_)
    ));
}

#[test]
fn d4_intake_preserves_source_in_registry_v2_and_cannot_be_moved() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let new = host
        .new_project(&new_operation_id().unwrap(), "fresh", "Fresh")
        .unwrap();
    host.move_project(
        &new_operation_id().unwrap(),
        &new.registration_id,
        1,
        &fixture.packages(),
        "moved",
    )
    .unwrap();
    let path = legacy_path(&fixture, "v2-registry.sqlite");
    let db = Connection::open(&path).unwrap();
    baseline(&db);
    db.close().unwrap();
    let before = inventory(&path);
    let operation = new_operation_id().unwrap();
    let imported = host
        .import_fixed_001(&operation, "imported", request(&fixture, &path))
        .unwrap();
    assert_eq!(
        host.recover_fixed_001_import(&operation, false).unwrap(),
        NewRecovery::Committed(imported.clone())
    );
    let refused = host
        .move_project(
            &new_operation_id().unwrap(),
            &imported.registration_id,
            1,
            &fixture.packages(),
            "unapproved",
        )
        .unwrap_err();
    assert!(refused.detail.contains("verified NEW lineage"), "{refused}");
    assert_eq!(
        host.read_project(&imported.registration_id, 1)
            .unwrap()
            .name,
        "Legacy Project"
    );
    assert!(!fixture.packages().join("unapproved").exists());
    verify_inventory(&path, &before);
}
