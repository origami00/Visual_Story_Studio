use super::*;
use crate::{bootstrap, manuscripts::Work};
use rusqlite::OpenFlags;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{self, BufRead, Write};

fn id() -> String {
    ids::new_id().unwrap()
}
pub(crate) struct Fixture {
    pub(crate) root: tempfile::TempDir,
    pub(crate) db: Connection,
    pub(crate) project: String,
    pub(crate) actor: String,
    pub(crate) work: Work,
    pub(crate) node: String,
    pub(crate) asset: String,
    pub(crate) version: String,
}
impl Fixture {
    pub(crate) fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("boards.sqlite");
        let project = id();
        let actor = id();
        bootstrap::initialize(root.path(), &path, &project, "合成分镜").unwrap();
        let mut db = crate::studio_tests::migrate_and_connect(root.path(), &path, &project);
        for (table, ddl) in [
            (
                "asset_library_items",
                include_str!(
                    "../../../../../crates/migration-runner/database/migrations/016_asset_library.sql"
                ),
            ),
            (
                "visual_boards",
                include_str!(
                    "../../../../../crates/migration-runner/database/migrations/018_visual_boards.sql"
                ),
            ),
        ] {
            let exists = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?)",
                    [table],
                    |r| r.get::<_, bool>(0),
                )
                .unwrap();
            if !exists {
                db.execute_batch(ddl).unwrap()
            }
        }
        let work = crate::save::create_work(&mut db, &project, &actor, "合成山行", &id()).unwrap();
        let template = id();
        let level = id();
        let node = id();
        let asset = id();
        let version = id();
        let image = include_bytes!("../../../tests/fixtures/shoreline-1.png");
        let hash = format!("{:x}", Sha256::digest(image));
        let relative = format!("assets/vss-{hash}.png");
        std::fs::create_dir_all(root.path().join("assets")).unwrap();
        std::fs::write(root.path().join(&relative), image).unwrap();
        db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?,?,'合成模板',1,1)",params![template,project]).unwrap();
        db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at) VALUES(?,?,0,'场',1,1)",params![level,template]).unwrap();
        db.execute(
            "UPDATE works SET structure_template_id=? WHERE id=?",
            params![template, work.id],
        )
        .unwrap();
        db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at) VALUES(?,?,?,?,'抵达山顶',1,1)",params![node,work.id,template,level]).unwrap();
        db.execute("INSERT INTO assets(id,project_id,asset_type,file_name,relative_path,mime_type,file_size,hash,availability_status,created_at,updated_at)
            VALUES(?,?,'reference','山色.png',?,'image/png',?,?,'available',1,1)",params![asset,project,relative,image.len() as i64,hash]).unwrap();
        db.execute("INSERT INTO asset_library_items(asset_id,project_id,title,created_at,updated_at) VALUES(?,?,'山色',1,1)",params![asset,project]).unwrap();
        db.execute("INSERT INTO asset_library_versions(id,asset_id,project_id,file_asset_id,version_no,source_name,width,height,created_at)
            VALUES(?,?,?,?,1,'山色.png',48,32,1)",params![version,asset,project,asset]).unwrap();
        Self {
            root,
            db,
            project,
            actor,
            work,
            node,
            asset,
            version,
        }
    }
    pub(crate) fn reopen(&mut self) {
        self.db = Connection::open_with_flags(
            self.root.path().join("boards.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_WRITE,
        )
        .unwrap();
        self.db
            .execute_batch(
                "PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF; PRAGMA recursive_triggers=ON",
            )
            .unwrap()
    }
    pub(crate) fn seed_board(&mut self) -> (String, String) {
        let r = self.request();
        self.save(&r).unwrap();
        (r.board.id, r.board.cards[0].id.clone())
    }
    fn request(&self) -> Request {
        let card = |i: i32| Card {
            id: id(),
            x: i * 220,
            y: 20,
            width: 200,
            height: 146,
            display: Display {
                kind: "shot".into(),
                title: format!("分镜 {}", i + 1),
                description: String::new(),
            },
            node_id: Some(self.node.clone()),
            asset_id: Some(self.asset.clone()),
            version_id: Some(self.version.clone()),
        };
        let cards = vec![card(0), card(1)];
        let link = |a: usize, b: usize| Edge {
            id: id(),
            source_id: cards[a].id.clone(),
            target_id: cards[b].id.clone(),
            connection_type: "cut".into(),
            label: "切换".into(),
        };
        Request {
            project_id: self.project.clone(),
            document_id: self.work.document_id.clone(),
            work_id: self.work.id.clone(),
            command_id: id(),
            expected_revision: 0,
            board: Board {
                id: id(),
                title: "山路".into(),
                board_type: "storyboard".into(),
                work_id: Some(self.work.id.clone()),
                view: View {
                    x: 12,
                    y: -50,
                    zoom: 75,
                },
                connections: vec![link(0, 1), link(1, 0)],
                cards,
            },
        }
    }
    fn save(&mut self, r: &Request) -> Result<Graph, String> {
        save(
            &mut self.db,
            &self.project,
            &self.actor,
            r,
            |tx, asset, version| {
                crate::asset_library::fixture::pin_image(
                    tx,
                    self.root.path(),
                    &self.project,
                    asset,
                    version,
                )
            },
        )
    }
}

#[test]
fn reopens_ordered_pins_and_cycles_and_replays_the_latest_snapshot() {
    let mut f = Fixture::new();
    let original = f.request();
    let first = f.save(&original).unwrap();
    assert_eq!(f.save(&original).unwrap(), first);
    let mut changed = f.request();
    changed.board = original.board.clone();
    assert_eq!(f.save(&changed).unwrap_err(), "REVISION_CONFLICT");
    changed.expected_revision = 1;
    changed.board.cards.reverse();
    changed.board.cards[0].x = 944;
    let after = f.save(&changed).unwrap();
    f.reopen();
    assert_eq!(read(&f.db, &f.project, &f.work.id, None).unwrap(), after);
    assert_eq!(f.save(&original).unwrap(), after);
    assert_eq!(after.boards[0].cards, changed.board.cards);
    assert_eq!(after.boards[0].connections.len(), 2);
    changed.board.title = "改写密封命令".into();
    assert_eq!(f.save(&changed).unwrap_err(), "IDEMPOTENCY_KEY_REUSED");
    let count:i64=f.db.query_row("SELECT count(*) FROM command_receipts r JOIN edit_operations o ON o.id=r.operation_id AND o.transaction_id=r.transaction_id
        JOIN edit_sessions s ON s.id=r.session_id AND s.id=o.session_id WHERE r.command_type='visual_board.save' AND o.target_id=? AND s.document_id=? AND s.status='closed'",
        params![original.board.id,original.document_id],|r|r.get(0)).unwrap();
    assert_eq!(count, 2);
    assert!(
        !f.db
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    assert_eq!(f.db.query_row("SELECT (SELECT count(*) FROM story_node_relations)+(SELECT count(*) FROM event_relations)",[],|r|r.get::<_,i64>(0)).unwrap(),0);
}
#[test]
fn gallery_reads_only_visible_active_links_and_retains_their_original_revision() {
    let mut f = Fixture::new();
    let mut r = f.request();
    f.save(&r).unwrap();
    let card = &r.board.cards[0].id;
    let active = id();
    for (link, role, deleted_at) in [(&active, "构图参考", None), (&id(), "已撤销用途", Some(2))]
    {
        f.db.execute("INSERT INTO asset_board_item_links
            (id,project_id,asset_id,version_id,board_id,board_item_id,target_revision,usage_role,created_at,deleted_at)
            VALUES(?1,?2,?3,?4,?5,?6,1,?7,1,?8)",
            params![link,f.project,f.asset,f.version,r.board.id,card,role,deleted_at]).unwrap();
    }
    r.expected_revision = 1;
    r.command_id = id();
    r.board.cards[0].display.title = "重新排演的构图".into();
    f.save(&r).unwrap();
    let other =
        crate::save::create_work(&mut f.db, &f.project, &f.actor, "合成异作", &id()).unwrap();
    f.reopen();
    assert_eq!(
        read(&f.db, &f.project, &other.id, Some(&r.board.id)).unwrap_err(),
        SCOPE
    );
    assert!(
        read(&f.db, &f.project, &f.work.id, None)
            .unwrap()
            .reference_images
            .is_empty()
    );
    let gallery = read(&f.db, &f.project, &f.work.id, Some(&r.board.id)).unwrap();
    assert_eq!(gallery.assets[0].source_name, "山色.png");
    assert_eq!(
        gallery.reference_images,
        [ReferenceImage {
            id: active,
            card_id: r.board.cards[0].id.clone(),
            asset_id: f.asset,
            version_id: f.version,
            usage_role: "构图参考".into(),
            linked_revision: 1,
            board_revision: 2,
        }]
    );
    f.db.execute(
        "UPDATE visual_boards SET status='archived' WHERE id=?1",
        [&r.board.id],
    )
    .unwrap();
    assert_eq!(
        read(&f.db, &f.project, &f.work.id, Some(&r.board.id)).unwrap_err(),
        SCOPE
    );
}

#[test]
fn rejects_foreign_work_or_image_and_rolls_back_failed_receipts() {
    let mut f = Fixture::new();
    let other = crate::save::create_work(&mut f.db, &f.project, &f.actor, "乙", &id()).unwrap();
    let mut r = f.request();
    r.document_id = other.document_id.clone();
    assert_eq!(f.save(&r).unwrap_err(), SCOPE);
    r.work_id = other.id.clone();
    r.board.work_id = Some(other.id.clone());
    assert_eq!(f.save(&r).unwrap_err(), SCOPE);
    let mut r = f.request();
    r.board.cards[0].version_id = Some(id());
    assert_eq!(f.save(&r).unwrap_err(), SCOPE);
    let mut r = f.request();
    r.board.connections[0].target_id = r.board.connections[0].source_id.clone();
    assert_eq!(f.save(&r).unwrap_err(), INVALID);
    let mut r = f.request();
    r.board.work_id = None;
    for c in &mut r.board.cards {
        c.node_id = None
    }
    f.db.execute_batch("CREATE TEMP TRIGGER fail_board BEFORE INSERT ON edit_operations BEGIN SELECT RAISE(ABORT,'synthetic'); END;").unwrap();
    assert!(f.save(&r).is_err());
    assert!(
        read(&f.db, &f.project, &f.work.id, None)
            .unwrap()
            .boards
            .is_empty()
    );
    f.db.execute_batch("DROP TRIGGER fail_board").unwrap();
    f.save(&r).unwrap();
    assert_eq!(
        read(&f.db, &f.project, &other.id, None).unwrap().boards[0].id,
        r.board.id
    );
    let mut moved = f.request();
    moved.expected_revision = 1;
    moved.board.id = r.board.id;
    assert_eq!(f.save(&moved).unwrap_err(), SCOPE);
    assert!(
        f.db.execute(
            "UPDATE board_items SET asset_version_id=? WHERE id=?",
            params![id(), r.board.cards[0].id]
        )
        .is_err()
    );
    assert!(
        f.db.execute(
            "UPDATE board_items SET work_id=?,node_id=? WHERE id=?",
            params![f.work.id, f.node, r.board.cards[0].id]
        )
        .is_err()
    );
}
#[test]
#[ignore = "test-only stdin transport for boards-flow.mjs"]
fn chromium_transport() {
    let mut f = Fixture::new();
    let reply = |v: Value| {
        println!("VSS_TEST {v}");
        io::stdout().flush().unwrap()
    };
    reply(
        json!({"ready":true,"projectId":f.project,"workId":f.work.id,"documentId":f.work.document_id}),
    );
    for line in io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let args = &msg["args"];
        let result = match msg["command"].as_str() {
            Some("read_visual_boards")
                if args["projectId"] == f.project && args["workId"] == f.work.id =>
            {
                f.reopen();
                read(
                    &f.db,
                    &f.project,
                    &f.work.id,
                    args["referenceBoardId"].as_str(),
                )
                .map(|g| json!(g))
            }
            Some("save_visual_board") => {
                let r: Request = serde_json::from_value(args["request"].clone()).unwrap();
                f.save(&r).map(|g| json!(g))
            }
            Some("preview_asset_image")
                if args["projectId"] == f.project
                    && args["assetId"] == f.asset
                    && args["versionId"] == f.version =>
            {
                crate::asset_library::fixture::image(
                    &f.db,
                    f.root.path(),
                    &f.project,
                    &f.asset,
                    Some(&f.version),
                )
                .map(|image| json!(image))
            }
            _ => Err(SCOPE.into()),
        };
        reply(match result {
            Ok(value) => json!({"id":msg["id"],"value":value}),
            Err(error) => json!({"id":msg["id"],"error":error}),
        });
    }
}

#[test]
fn new_board_images_require_real_bytes_while_replays_and_unrelated_edits_retain_history() {
    let mut f = Fixture::new();
    let original = f.request();
    let relative: String =
        f.db.query_row(
            "SELECT relative_path FROM assets WHERE id=?",
            [&f.asset],
            |r| r.get(0),
        )
        .unwrap();
    let path = f.root.path().join(relative);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, vec![0; bytes.len()]).unwrap();
    assert!(f.save(&original).is_err());
    assert_eq!(
        read(&f.db, &f.project, &f.work.id, None).unwrap().revision,
        0
    );
    std::fs::write(&path, bytes).unwrap();
    let saved = f.save(&original).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(f.save(&original).unwrap(), saved);
    let mut edit = original;
    edit.command_id = id();
    edit.expected_revision = 1;
    edit.board.title = "仍可编辑的旧板".into();
    let retained = f.save(&edit).unwrap();
    assert_eq!(retained.revision, 2);
    edit.command_id = id();
    edit.expected_revision = 2;
    let mut new_card = edit.board.cards[0].clone();
    new_card.id = id();
    edit.board.cards.push(new_card);
    assert!(f.save(&edit).is_err());
    assert_eq!(
        read(&f.db, &f.project, &f.work.id, None).unwrap().revision,
        2
    );
}
#[test]
fn pin_is_acquired_once_and_released_only_after_the_receipt_becomes_visible() {
    use std::{cell::Cell, rc::Rc};
    struct Pin {
        reader: Connection,
        visible: Rc<Cell<i64>>,
    }
    impl Drop for Pin {
        fn drop(&mut self) {
            let count = self
                .reader
                .query_row(
                    "SELECT count(*) FROM command_receipts WHERE command_type='visual_board.save'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            self.visible.set(count);
        }
    }
    let mut f = Fixture::new();
    let original = f.request();
    let visible = Rc::new(Cell::new(0));
    let mut calls = 0;
    save(&mut f.db, &f.project, &f.actor, &original, |_, _, _| {
        calls += 1;
        Ok(Pin {
            reader: Connection::open(f.root.path().join("boards.sqlite")).unwrap(),
            visible: visible.clone(),
        })
    })
    .unwrap();
    assert_eq!(calls, 1);
    assert_eq!(visible.get(), 1);
}

#[test]
fn saved_board_handoff_checks_exact_bytes_and_seals_authored_content() {
    let mut fixture = Fixture::new();
    let (board, card) = fixture.seed_board();
    fixture.db.execute(
        "UPDATE board_items SET display_json=json_set(display_json,'$.description',?1) WHERE id=?2",
        params!["文字 <script>合成</script> & 尾行",card],
    ).unwrap();
    let request = handoff::Request {
        project_id: fixture.project.clone(),
        work_id: fixture.work.id.clone(),
        document_id: fixture.work.document_id.clone(),
        board_id: board,
        board_revision: read(&fixture.db, &fixture.project, &fixture.work.id, None)
            .unwrap()
            .revision,
    };
    let render = |context: &Fixture| {
        handoff::render(&context.db, &context.project, &request, |tx, a, v| {
            crate::asset_library::fixture::handoff_image(
                tx,
                context.root.path(),
                &context.project,
                a,
                v,
            )
        })
    };
    let checked = render(&fixture).unwrap();
    let seal = checked.preview.seal.clone().unwrap();
    assert_eq!(checked.preview.images, 2);
    let (name, bytes) = checked.into_publication(&seal).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(name.starts_with("storyboard-") && name.ends_with(".html"));
    assert!(text.contains("文字 &lt;script&gt;合成&lt;/script&gt; &amp; 尾行"));
    assert!(!text.contains("<script>"));
    assert!(!text.contains(fixture.root.path().to_str().unwrap()));
    assert!(text.contains("data:image/png;base64,"));
    #[cfg(windows)]
    {
        let destination = tempfile::tempdir().unwrap();
        let folder = crate::folder::FolderGuard::open(destination.path()).unwrap();
        let first = render(&fixture).unwrap().publish(&folder, &seal).unwrap();
        assert_eq!(name, first);
        assert_eq!(
            render(&fixture)
                .unwrap()
                .publish(&folder, &seal)
                .unwrap_err(),
            "BOARD_HANDOFF_IO"
        );
        assert_eq!(
            std::fs::read_to_string(destination.path().join(first)).unwrap(),
            text
        );
    }
    fixture.reopen();
    assert_eq!(
        render(&fixture).unwrap().preview.seal.as_deref(),
        Some(seal.as_str())
    );
    fixture
        .db
        .execute(
            "UPDATE works SET shot_list_revision=shot_list_revision+1 WHERE id=?1",
            [&fixture.work.id],
        )
        .unwrap();
    assert_eq!(
        render(&fixture)
            .unwrap()
            .into_publication(&seal)
            .unwrap_err(),
        "REVISION_CONFLICT"
    );
    let relative: String = fixture
        .db
        .query_row(
            "SELECT relative_path FROM assets WHERE id=?1",
            [&fixture.asset],
            |row| row.get(0),
        )
        .unwrap();
    std::fs::write(
        fixture.root.path().join(relative),
        b"synthetic changed file",
    )
    .unwrap();
    let broken = render(&fixture).unwrap();
    assert_eq!(broken.preview.missing.len(), 2);
    assert!(broken.preview.file_name.is_none());
    assert_eq!(
        broken.into_publication(&seal).unwrap_err(),
        "BOARD_HANDOFF_MISSING"
    );
}
