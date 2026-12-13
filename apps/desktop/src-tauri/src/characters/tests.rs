use super::*;
use crate::{bootstrap, manuscripts::Work, save};
use rusqlite::params;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Barrier},
    thread,
    time::Duration,
};
use tempfile::TempDir;
use types::{CharacterFields, RelationFields, Revision, Trait, WorkFields};

pub(crate) struct Fixture {
    _folder: TempDir,
    pub(crate) path: PathBuf,
    pub(crate) project: String,
    pub(crate) actor: String,
    pub(crate) primary: Work,
    pub(crate) second: Work,
}

pub(crate) fn connect(path: &Path) -> Connection {
    let conn = Connection::open(path).unwrap();
    conn.busy_timeout(Duration::from_secs(2)).unwrap();
    conn.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA trusted_schema=OFF;",
    )
    .unwrap();
    conn
}

impl Fixture {
    pub(crate) fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("project.sqlite3");
        let project = ids::new_id().unwrap();
        let actor = ids::new_id().unwrap();
        bootstrap::initialize(folder.path(), &path, &project, "合成角色测试").unwrap();
        let mut db = connect(&path);
        let old_version: i64 = db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        // The old Development writer builds a v4 package. Exercise the original
        // upgrade scripts in order while the runner integration is assembled.
        let migrations = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../crates/migration-runner/database/migrations");
        for (version, name) in [
            (5, "005_d09_assets.sql"),
            (6, "006_work_metadata.sql"),
            (7, "007_story_events.sql"),
            (8, "008_cast_lore.sql"),
        ] {
            if old_version < version {
                let tx = db
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .unwrap();
                tx.execute_batch(&fs::read_to_string(migrations.join(name)).unwrap())
                    .unwrap();
                assert!(
                    !tx.prepare("PRAGMA foreign_key_check")
                        .unwrap()
                        .exists([])
                        .unwrap()
                );
                tx.commit().unwrap();
            }
        }
        let primary =
            save::create_work(&mut db, &project, &actor, "长篇", &ids::new_id().unwrap()).unwrap();
        let second =
            save::create_work(&mut db, &project, &actor, "剧本", &ids::new_id().unwrap()).unwrap();
        Self {
            _folder: folder,
            path,
            project,
            actor,
            primary,
            second,
        }
    }

    fn commit(&self, db: &mut Connection, request: Request) -> Result<CommitResult, String> {
        commit(
            db,
            &self.project,
            &self.actor,
            &self.primary.document_id,
            request,
        )
    }

    fn cast(&self, db: &Connection) -> Data {
        load(db, &self.project).unwrap()
    }

    fn event(&self, db: &Connection, project: &str, title: &str) -> String {
        let id = ids::new_id().unwrap();
        db.execute(
            "INSERT INTO story_events(id, project_id, title, event_category, created_at, updated_at)
             VALUES(?1, ?2, ?3, 'test', 1, 1)",
            params![id, project, title],
        ).unwrap();
        id
    }
}

fn request(data: &Data, edit: Edit, endpoints: &[&str]) -> Request {
    Request {
        project_id: data.project_id.clone(),
        expected_snapshot: data.snapshot.clone(),
        command_id: ids::new_id().unwrap(),
        revisions: endpoints
            .iter()
            .map(|id| Revision {
                character_id: (*id).to_owned(),
                revision: data.active_person(id).unwrap().revision,
            })
            .collect(),
        edit,
    }
}

fn person(name: &str, id: Option<String>) -> Edit {
    Edit::SaveCharacter {
        character_id: id,
        fields: CharacterFields {
            name: name.into(),
            character_type: "领航员".into(),
            description: "第一行\r\n第二行".into(),
            aliases: vec!["阿舟".into()],
            profile: [(Trait::Goal, "寻找旧航线".into())].into(),
        },
    }
}

fn appearance(character_id: &str, work_id: &str) -> Edit {
    Edit::AssignWork {
        character_id: character_id.into(),
        work_id: work_id.into(),
        fields: WorkFields {
            display_name: Some("陆师傅".into()),
            usage_role: "向导".into(),
            role_description: "本作专用说明".into(),
            local_profile: [(Trait::Goal, "前往北岸".into())].into(),
        },
    }
}

#[test]
fn creates_same_names_and_preserves_local_appearance_and_revision_after_reopen() {
    let fixture = Fixture::new();
    let mut db = connect(&fixture.path);
    let before = fixture.cast(&db);
    assert!(before.characters.is_empty());
    let create = request(&before, person("陆沉舟", None), &[]);
    let wire = serde_json::to_vec(&create).unwrap();
    let first = fixture.commit(&mut db, create).unwrap();
    let canonical = &first.receipt.record_id;
    let second = fixture
        .commit(&mut db, request(&first.data, person("陆沉舟", None), &[]))
        .unwrap();
    assert_ne!(canonical, &second.receipt.record_id);
    assert!(
        second
            .data
            .characters
            .iter()
            .all(|row| row.fields.name == "陆沉舟")
    );
    let next = fixture
        .commit(
            &mut db,
            request(
                &second.data,
                appearance(canonical, &fixture.second.id),
                &[canonical],
            ),
        )
        .unwrap();
    let link = &next.receipt.record_id;
    assert_eq!(
        next.data.links[0].fields.local_profile[&Trait::Goal],
        "前往北岸"
    );
    assert_eq!(
        next.data.active_person(canonical).unwrap().fields.profile[&Trait::Goal],
        "寻找旧航线"
    );
    assert_eq!(next.data.active_person(canonical).unwrap().revision, 1);
    let repeat = fixture
        .commit(
            &mut db,
            request(
                &next.data,
                appearance(canonical, &fixture.second.id),
                &[canonical],
            ),
        )
        .unwrap();
    assert_ne!(repeat.data.snapshot, next.data.snapshot);
    assert_eq!(repeat.receipt.record_id, *link);
    let leave = request(
        &repeat.data,
        Edit::LeaveWork {
            character_id: canonical.clone(),
            link_id: link.clone(),
        },
        &[canonical],
    );
    let left = fixture.commit(&mut db, leave).unwrap();
    assert!(!left.data.links[0].active);
    assert_eq!(
        left.data.links[0].fields.display_name.as_deref(),
        Some("陆师傅")
    );
    let back = fixture
        .commit(
            &mut db,
            request(
                &left.data,
                appearance(canonical, &fixture.second.id),
                &[canonical],
            ),
        )
        .unwrap();
    assert_eq!(back.receipt.record_id, *link);
    let draft = request(
        &back.data,
        person("陆沉舟（更新）", Some(canonical.clone())),
        &[canonical],
    );
    let edited = fixture.commit(&mut db, draft).unwrap();
    assert_eq!(edited.data.active_person(canonical).unwrap().revision, 2);
    assert!(
        db.execute("DELETE FROM character_work_links WHERE id=?1", [link])
            .is_err()
    );
    drop(db);

    let mut reopened = connect(&fixture.path);
    let written = fixture.cast(&reopened);
    assert_eq!(written.snapshot, edited.data.snapshot);
    assert_eq!(written.links[0].id, *link);
    assert_eq!(
        written.active_person(canonical).unwrap().fields.description,
        "第一行\r\n第二行"
    );
    let replay = fixture
        .commit(&mut reopened, serde_json::from_slice(&wire).unwrap())
        .unwrap();
    assert_eq!(replay.receipt.record_id, *canonical);
    assert_eq!(replay.receipt.snapshot, first.receipt.snapshot);
    assert_eq!(replay.data.snapshot, written.snapshot);
    let mut reused: Request = serde_json::from_slice(&wire).unwrap();
    reused.edit = person("不同输入", None);
    assert_eq!(
        fixture.commit(&mut reopened, reused).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    let targets: (i64, i64) = reopened
        .query_row(
            "SELECT count(*), count(DISTINCT o.target_id) FROM edit_operations o
         JOIN edit_sessions s ON s.id=o.session_id
         WHERE o.operation_type LIKE 'character.%' AND s.document_id=?1 AND s.status='closed'",
            [&fixture.primary.document_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(targets, (7, 3));
}

#[test]
fn checks_revision_project_document_and_event_boundaries() {
    let fixture = Fixture::new();
    let mut db = connect(&fixture.path);
    let start = fixture.event(&db, &fixture.project, "封港");
    let end = fixture.event(&db, &fixture.project, "复航");
    let foreign = ids::new_id().unwrap();
    db.execute(
        "INSERT INTO projects(id, name, created_at, updated_at) VALUES(?1,'异项目',1,1)",
        [&foreign],
    )
    .unwrap();
    let outside = fixture.event(&db, &foreign, "另一个项目的事件");
    let foreign_doc = save::create_work(
        &mut db,
        &foreign,
        &fixture.actor,
        "另一份作品",
        &ids::new_id().unwrap(),
    )
    .unwrap();
    let fresh = fixture.cast(&db);
    let denied = request(&fresh, person("保存结果将回滚", None), &[]);
    assert_eq!(
        commit(
            &mut db,
            &fixture.project,
            &fixture.actor,
            &foreign_doc.document_id,
            denied
        )
        .unwrap_err(),
        MISSING,
    );
    assert_eq!(fixture.cast(&db).snapshot, fresh.snapshot);
    let mut wrong = request(&fresh, person("不同项目", None), &[]);
    wrong.project_id = foreign;
    assert_eq!(
        fixture.commit(&mut db, wrong).unwrap_err(),
        "COMMAND_PERMISSION_DENIED"
    );
    let first = fixture
        .commit(&mut db, request(&fresh, person("人物甲", None), &[]))
        .unwrap();
    let second = fixture
        .commit(&mut db, request(&first.data, person("人物乙", None), &[]))
        .unwrap();
    let source = &first.receipt.record_id;
    let target = &second.receipt.record_id;
    let fields = RelationFields {
        source_character_id: source.clone(),
        target_character_id: target.clone(),
        relation_type: "同行".into(),
        description: "单向".into(),
        valid_from_event_id: Some(start.clone()),
    };
    let mut stale = request(
        &second.data,
        Edit::AddRelation {
            fields: fields.clone(),
        },
        &[source, target],
    );
    stale.revisions[1].revision += 1;
    assert_eq!(fixture.commit(&mut db, stale).unwrap_err(), CONFLICT);
    let edge = fixture
        .commit(
            &mut db,
            request(
                &second.data,
                Edit::AddRelation { fields },
                &[source, target],
            ),
        )
        .unwrap();
    let relation_id = &edge.receipt.record_id;
    for (event, error) in [(&outside, MISSING), (&start, INVALID)] {
        let command = request(
            &edge.data,
            Edit::EndRelation {
                relation_id: relation_id.clone(),
                valid_to_event_id: event.clone(),
            },
            &[source, target],
        );
        assert_eq!(fixture.commit(&mut db, command).unwrap_err(), error);
    }
    let finish = request(
        &edge.data,
        Edit::EndRelation {
            relation_id: relation_id.clone(),
            valid_to_event_id: end.clone(),
        },
        &[source, target],
    );
    let ended = fixture.commit(&mut db, finish).unwrap();
    assert!(ended.data.relations[0].ended);
    assert_eq!(
        ended.data.relations[0].fields.valid_from_event_id.as_ref(),
        Some(&start)
    );
    assert_eq!(
        ended.data.relations[0].valid_to_event_id.as_ref(),
        Some(&end)
    );
    assert!(
        db.execute(
            "UPDATE character_relations SET valid_to_event_id=?1 WHERE id=?2",
            params![outside, relation_id]
        )
        .is_err()
    );
    assert!(
        db.execute("DELETE FROM character_relations WHERE id=?1", [relation_id])
            .is_err()
    );
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn concurrent_native_writers_reject_the_stale_snapshot() {
    let fixture = Fixture::new();
    let data = fixture.cast(&connect(&fixture.path));
    let barrier = Arc::new(Barrier::new(2));
    let results = thread::scope(|scope| {
        let submit = |name| {
            let barrier = barrier.clone();
            let fixture = &fixture;
            let command = request(&data, person(name, None), &[]);
            scope.spawn(move || {
                let mut db = connect(&fixture.path);
                barrier.wait();
                fixture.commit(&mut db, command)
            })
        };
        let first = submit("同时写入甲");
        let second = submit("同时写入乙");
        [first.join().unwrap(), second.join().unwrap()]
    });
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(
        results.into_iter().find_map(Result::err).as_deref(),
        Some(CONFLICT)
    );
    assert_eq!(fixture.cast(&connect(&fixture.path)).characters.len(), 1);
}
