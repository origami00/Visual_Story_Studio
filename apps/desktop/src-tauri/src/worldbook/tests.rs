use super::*;
use crate::characters::tests::{Fixture, connect};
use rusqlite::{Connection, params};
use types::{LoreFields, ReviewRequest, TargetType, WorldFields, WorldType};

pub(crate) fn fixture() -> (Fixture, Connection) {
    let fixture = Fixture::new();
    let db = connect(&fixture.path);
    let version: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    // Until the shared runner registers 010, run its exact script locally.
    if version < 10 {
        let tx = db.unchecked_transaction().unwrap();
        tx.execute_batch(include_str!(
            "../../../../../crates/migration-runner/database/migrations/010_worldbook.sql"
        ))
        .unwrap();
        assert!(
            !tx.prepare("PRAGMA foreign_key_check")
                .unwrap()
                .exists([])
                .unwrap()
        );
        tx.pragma_update(None, "user_version", 10).unwrap();
        tx.commit().unwrap();
    }
    (fixture, db)
}

fn request(data: &Data, edit: Edit) -> Request {
    Request {
        project_id: data.project_id.clone(),
        snapshot: data.snapshot.clone(),
        command_id: ids::new_id().unwrap(),
        edit,
    }
}

fn execute(
    fixture: &Fixture,
    db: &mut Connection,
    request: Request,
) -> Result<CommitResult, String> {
    commit(
        db,
        &fixture.project,
        &fixture.actor,
        &fixture.primary.document_id,
        request,
    )
}

fn world(name: &str, id: Option<(String, i64)>, parent_world_id: Option<String>) -> Edit {
    let (world_id, revision) = id
        .map(|(id, revision)| (Some(id), Some(revision)))
        .unwrap_or_default();
    Edit::SaveWorld {
        world_id,
        revision,
        fields: WorldFields {
            name: name.into(),
            description: String::new(),
            world_type: WorldType::Parallel,
            parent_world_id,
        },
    }
}

fn lore(name: &str, id: Option<(String, i64)>, world_id: Option<String>) -> Edit {
    let (entity_id, base_revision) = id
        .map(|(id, revision)| (Some(id), Some(revision)))
        .unwrap_or_default();
    Edit::Propose {
        entity_id,
        base_revision,
        fields: LoreFields {
            name: name.into(),
            description: "经由档案证实。".into(),
            world_id,
            entity_type: "地名".into(),
            attributes: vec![],
            sources: vec!["测试档案".into()],
        },
    }
}

fn review(data: &Data, id: &str) -> ReviewRequest {
    let entry = data
        .proposals
        .iter()
        .find(|p| p.version.record.id == id)
        .unwrap();
    ReviewRequest {
        proposal_id: id.into(),
        revision: entry.version.revision,
        entity_id: entry.entity_id.clone(),
        base_revision: entry.base_revision,
    }
}

fn published(f: &Fixture, db: &mut Connection, data: Data, edit: Edit) -> CommitResult {
    let draft = execute(f, db, request(&data, edit)).unwrap();
    let id = &draft.receipt.record_id;
    let pending = execute(
        f,
        db,
        request(&draft.data, Edit::RequestReview(review(&draft.data, id))),
    )
    .unwrap();
    execute(
        f,
        db,
        request(&pending.data, Edit::Confirm(review(&pending.data, id))),
    )
    .unwrap()
}

#[test]
fn world_hierarchy_and_typed_character_usage_survive_reopen() {
    let (fixture, mut db) = fixture();
    let empty = load(&db, &fixture.project).unwrap();
    let root = execute(
        &fixture,
        &mut db,
        request(&empty, world("明河", None, None)),
    )
    .unwrap();
    let child = execute(
        &fixture,
        &mut db,
        request(
            &root.data,
            world("逆潮", None, Some(root.receipt.record_id.clone())),
        ),
    )
    .unwrap();
    let cycle = world(
        "明河",
        Some((root.receipt.record_id.clone(), 1)),
        Some(child.receipt.record_id.clone()),
    );
    assert_eq!(
        execute(&fixture, &mut db, request(&child.data, cycle)).unwrap_err(),
        INVALID
    );
    assert!(
        db.execute(
            "UPDATE worlds SET parent_world_id=?1 WHERE id=?2",
            params![child.receipt.record_id, root.receipt.record_id]
        )
        .is_err()
    );
    let other = ids::new_id().unwrap();
    db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'异项目',1,1)",
        [&other],
    )
    .unwrap();
    let foreign = ids::new_id().unwrap();
    db.execute("INSERT INTO worlds(id,project_id,name,world_type,created_at,updated_at) VALUES(?1,?2,'异世界','main',1,1)",
        params![foreign,other]).unwrap();
    let wrong_world = lore("跨项目", None, Some(foreign));
    assert_eq!(
        execute(&fixture, &mut db, request(&child.data, wrong_world)).unwrap_err(),
        MISSING
    );
    let canonical = published(
        &fixture,
        &mut db,
        child.data,
        lore("旧港", None, Some(root.receipt.record_id.clone())),
    );
    let person = ids::new_id().unwrap();
    db.execute("INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES(?1,?2,'同名人','测试',1,1)",
        params![person,fixture.project]).unwrap();
    let view = load(&db, &fixture.project).unwrap();
    let command = request(
        &view,
        Edit::Use {
            entity_id: canonical.receipt.record_id.clone(),
            revision: 1,
            target_type: TargetType::Character,
            target_id: person.clone(),
            usage_role: "所属".into(),
            alias: "旧水门".into(),
            context_note: "仅作引用".into(),
        },
    );
    let wire = serde_json::to_vec(&command).unwrap();
    let applied = execute(&fixture, &mut db, command).unwrap();
    assert_eq!(applied.data.usages[0].target_id, person);
    let cast =
        serde_json::to_value(crate::characters::load(&db, &fixture.project).unwrap()).unwrap();
    assert_eq!(cast["references"][0]["characterId"], person);
    assert_eq!(cast["references"][0]["id"], applied.receipt.record_id);
    assert_eq!(
        cast["references"][0]["targetId"],
        canonical.receipt.record_id
    );
    assert_eq!(cast["references"][0]["type"], "lore");

    assert_eq!(
        applied.data.entities[0].fields.world_id.as_ref(),
        Some(&root.receipt.record_id)
    );
    assert_eq!(applied.data.entities[0].version.revision, 1);
    db.execute(
        "UPDATE works SET archived_at=2 WHERE id=?1",
        [&fixture.second.id],
    )
    .unwrap();
    let latest = load(&db, &fixture.project).unwrap();
    assert!(
        latest
            .targets
            .iter()
            .any(|target| target.record.id == fixture.second.id && target.archived)
    );
    drop(db);
    let mut reopened = connect(&fixture.path);
    let replay = execute(
        &fixture,
        &mut reopened,
        serde_json::from_slice(&wire).unwrap(),
    )
    .unwrap();
    assert_eq!(replay.receipt.record_id, applied.receipt.record_id);
    assert_eq!(replay.data.usages.len(), 1);
    assert_eq!(replay.data.snapshot, latest.snapshot);
}

#[test]
fn proposal_changes_require_explicit_confirmation_and_keep_verified_history() {
    let (fixture, mut db) = fixture();
    let empty = load(&db, &fixture.project).unwrap();
    let draft = execute(
        &fixture,
        &mut db,
        request(&empty, lore("微雨站", None, None)),
    )
    .unwrap();
    let id = &draft.receipt.record_id;
    assert!(draft.data.entities.is_empty());
    let invalid = request(&draft.data, Edit::Confirm(review(&draft.data, id)));
    assert_eq!(execute(&fixture, &mut db, invalid).unwrap_err(), INVALID);
    let pending = execute(
        &fixture,
        &mut db,
        request(&draft.data, Edit::RequestReview(review(&draft.data, id))),
    )
    .unwrap();
    assert!(pending.data.entities.is_empty());
    let wire = request(&pending.data, Edit::Confirm(review(&pending.data, id)));
    let frozen = serde_json::to_vec(&wire).unwrap();
    let first = execute(&fixture, &mut db, wire).unwrap();
    let canonical_id = &first.receipt.record_id;
    assert_ne!(id, canonical_id);
    assert_eq!(first.data.history.len(), 1);
    assert_eq!(first.data.history[0].fields.name, "微雨站");
    let replay = execute(&fixture, &mut db, serde_json::from_slice(&frozen).unwrap()).unwrap();
    assert_eq!(replay.receipt.snapshot, first.receipt.snapshot);
    assert!(replay.data.proposals.is_empty());
    let stale = execute(
        &fixture,
        &mut db,
        request(
            &first.data,
            lore("改法 A", Some((canonical_id.clone(), 1)), None),
        ),
    )
    .unwrap();
    let stale_id = &stale.receipt.record_id;
    let waiting = execute(
        &fixture,
        &mut db,
        request(
            &stale.data,
            Edit::RequestReview(review(&stale.data, stale_id)),
        ),
    )
    .unwrap();
    let next = published(
        &fixture,
        &mut db,
        waiting.data,
        lore("改法 B", Some((canonical_id.clone(), 1)), None),
    );
    assert_eq!(next.receipt.record_id, *canonical_id);
    assert_eq!(next.data.entities[0].fields.name, "改法 B");
    assert_eq!(next.data.entities[0].version.revision, 2);
    assert_eq!(next.data.history[0].fields.name, "微雨站");
    assert_eq!(next.data.history[1].fields.name, "改法 B");
    let expired = request(&next.data, Edit::Confirm(review(&next.data, stale_id)));
    assert_eq!(execute(&fixture, &mut db, expired).unwrap_err(), CONFLICT);
    let rejected = execute(
        &fixture,
        &mut db,
        request(&next.data, Edit::Reject(review(&next.data, stale_id))),
    )
    .unwrap();
    assert!(rejected.data.proposals.is_empty());
    assert_eq!(rejected.data.history.len(), 2);
    let audit: i64 = db
        .query_row(
            "SELECT count(*) FROM lore_proposals WHERE stage IN ('confirmed','rejected')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(audit, 3);
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

fn rules_fixture() -> (Fixture, Connection) {
    let (fixture, db) = fixture();
    let version: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    let migrations = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../crates/migration-runner/database/migrations");
    for (target, script) in [(11, "011_timelines.sql"), (12, "012_setting_rules.sql")] {
        if version < target {
            let tx = db.unchecked_transaction().unwrap();
            let sql = std::fs::read_to_string(migrations.join(script)).unwrap();
            tx.execute_batch(&sql).unwrap();
            assert!(
                !tx.prepare("PRAGMA foreign_key_check")
                    .unwrap()
                    .exists([])
                    .unwrap()
            );
            tx.pragma_update(None, "user_version", target).unwrap();
            tx.commit().unwrap();
        }
    }
    (fixture, db)
}

fn rule(name: &str, permitted: bool, hour: serde_json::Value) -> super::rules::RuleFields {
    use super::rules::{Mode, Scope};
    super::rules::RuleFields {
        rule_scope: Scope::Project,
        world_id: None,
        timeline_id: None,
        rule_set_id: "港务".into(),
        name: name.into(),
        description: String::new(),
        condition_values: [("时段".into(), hour)].into(),
        consequence_values: [("可通行".into(), json!(permitted))].into(),
        inheritance_mode: Mode::Inherit,
        supersedes_rule_id: None,
        priority: 10,
    }
}

fn rule_edit(fields: super::rules::RuleFields, prior: Option<(&str, i64)>) -> Edit {
    Edit::SaveRule {
        rule_id: prior.map(|(id, _)| id.to_owned()),
        revision: prior.map(|(_, revision)| revision),
        fields,
    }
}

#[test]
fn only_overlapping_contradictions_are_recorded_and_rule_edits_close_the_conflict() {
    let (fixture, mut db) = rules_fixture();
    let empty = load(&db, &fixture.project).unwrap();
    let first = execute(
        &fixture,
        &mut db,
        request(&empty, rule_edit(rule("限航", false, json!(1)), None)),
    )
    .unwrap();
    let a = &first.receipt.record_id;
    let separate = execute(
        &fixture,
        &mut db,
        request(&first.data, rule_edit(rule("限航", true, json!(2)), None)),
    )
    .unwrap();
    assert!(
        separate
            .data
            .rules
            .iter()
            .all(|rule| rule.conflicts_with.is_empty())
    );
    let overlapping = request(
        &separate.data,
        rule_edit(rule("临时通行", true, json!(1.0)), None),
    );
    let sealed = serde_json::to_vec(&overlapping).unwrap();
    let conflict = execute(&fixture, &mut db, overlapping).unwrap();
    let b = &conflict.receipt.record_id;
    assert!(
        conflict
            .data
            .rules
            .iter()
            .any(|rule| rule.version.record.id == *a && rule.conflicts_with == [b.clone()])
    );
    assert_eq!(
        conflict
            .data
            .rules
            .iter()
            .filter(|rule| rule.conflict_status == "conflicted")
            .count(),
        2
    );
    let proof: String = db
        .query_row("SELECT evidence_json FROM rule_conflicts", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&proof).unwrap(),
        json!({"effectKeys":["可通行"]})
    );
    let replay = execute(&fixture, &mut db, serde_json::from_slice(&sealed).unwrap()).unwrap();
    assert_eq!(replay.receipt.record_id, *b);
    assert_eq!(
        db.query_row("SELECT count(*) FROM rule_conflicts", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        1
    );

    let stale = request(
        &first.data,
        rule_edit(rule("旧快照", true, json!(1)), Some((a, 1))),
    );
    assert_eq!(execute(&fixture, &mut db, stale).unwrap_err(), CONFLICT);
    let patch = request(
        &conflict.data,
        rule_edit(rule("修订临时通行", false, json!(1)), Some((b, 1))),
    );
    let resolved = execute(&fixture, &mut db, patch).unwrap();
    assert!(
        resolved
            .data
            .rules
            .iter()
            .all(|r| r.conflicts_with.is_empty())
    );
    assert_eq!(
        resolved
            .data
            .rules
            .iter()
            .filter(|r| r.conflict_status == "resolved" && r.resolution_note.is_some())
            .count(),
        2
    );
    let note: String = db
        .query_row(
            "SELECT resolution_note FROM rule_conflicts WHERE resolution_status='resolved'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!note.is_empty());
    assert!(
        db.execute("UPDATE rule_conflicts SET evidence_json='{}'", [])
            .is_err()
    );
    drop(db);
    let reopened = load(&connect(&fixture.path), &fixture.project).unwrap();
    assert_eq!(reopened.snapshot, resolved.data.snapshot);
}

#[test]
fn setting_inheritance_is_typed_to_the_applicable_world_and_timeline() {
    use super::rules::{Mode, Scope};
    let (fixture, mut db) = rules_fixture();
    let project = load(&db, &fixture.project).unwrap();
    let coast = execute(
        &fixture,
        &mut db,
        request(&project, world("海岸", None, None)),
    )
    .unwrap();
    let sea = execute(
        &fixture,
        &mut db,
        request(&coast.data, world("远海", None, None)),
    )
    .unwrap();
    let coast_id = &coast.receipt.record_id;
    let sea_id = &sea.receipt.record_id;
    let line = ids::new_id().unwrap();
    db.execute(
        "INSERT INTO timelines(id,project_id,world_id,name,time_model,created_at,updated_at)
        VALUES(?1,?2,?3,'退潮线','linear',2,2)",
        params![line, fixture.project, coast_id],
    )
    .unwrap();
    db.execute("INSERT INTO calendars(id,project_id,world_id,name,epoch_definition_json,created_at,updated_at)
        VALUES(?1,?2,?3,'潮历','{\"元年\":\"大潮\"}',2,2)",params![ids::new_id().unwrap(),fixture.project,coast_id]).unwrap();
    let ready = load(&db, &fixture.project).unwrap();
    assert_eq!(ready.calendars[0].conversion, None);
    assert!(ready.calendars[0].epoch.contains("大潮"));
    assert_eq!(ready.timelines[0].world_id, *coast_id);
    let base = execute(
        &fixture,
        &mut db,
        request(&ready, rule_edit(rule("港务总则", false, json!(1)), None)),
    )
    .unwrap();
    let mut regional = rule("远海延伸", true, json!(1));
    regional.rule_scope = Scope::World;
    regional.world_id = Some(sea_id.clone());
    regional.inheritance_mode = Mode::Extend;
    regional.supersedes_rule_id = Some(base.receipt.record_id.clone());
    let inherited = execute(
        &fixture,
        &mut db,
        request(&base.data, rule_edit(regional, None)),
    )
    .unwrap();
    let mut timeline = rule("特殊潮水", true, json!(1));
    timeline.rule_scope = Scope::Timeline;
    timeline.timeline_id = Some(line.clone());
    timeline.inheritance_mode = Mode::Override;
    timeline.supersedes_rule_id = Some(inherited.receipt.record_id.clone());
    let wrong = request(&inherited.data, rule_edit(timeline.clone(), None));
    assert_eq!(execute(&fixture, &mut db, wrong).unwrap_err(), INVALID);
    timeline.supersedes_rule_id = Some(base.receipt.record_id.clone());
    let applied = execute(
        &fixture,
        &mut db,
        request(&inherited.data, rule_edit(timeline, None)),
    )
    .unwrap();
    assert_eq!(applied.data.rules.len(), 3);
    assert!(
        db.execute(
            "UPDATE setting_rules SET supersedes_rule_id=?1 WHERE id=?2",
            params![inherited.receipt.record_id, applied.receipt.record_id]
        )
        .is_err()
    );
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}
