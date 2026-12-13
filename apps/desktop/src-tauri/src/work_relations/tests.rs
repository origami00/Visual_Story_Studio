use super::*;
use crate::{save, studio_tests::migrated_memory};
fn id() -> String {
    ids::new_id().unwrap()
}
struct Setup {
    db: Connection,
    project: String,
    actor: String,
    doc: String,
    first: String,
    next: String,
}
impl Setup {
    fn new() -> Self {
        let (mut db, project) = migrated_memory();
        let actor = id();
        let first = save::create_work(&mut db, &project, &actor, "原著", &id()).unwrap();
        let next = save::create_work(&mut db, &project, &actor, "续篇", &id()).unwrap();
        Self {
            db,
            project,
            actor,
            doc: first.document_id,
            first: first.id,
            next: next.id,
        }
    }
    fn request(&self, edit: Edit) -> Request {
        Request {
            project_id: self.project.clone(),
            document_id: self.doc.clone(),
            expected_snapshot: load(&self.db, &self.project, &self.doc).unwrap().snapshot,
            command_id: id(),
            edit,
        }
    }
    fn submit(&mut self, r: &Request) -> Result<Saved, String> {
        commit(&mut self.db, &self.project, &self.actor, r)
    }
    fn link(&self) -> Request {
        self.request(Edit::Create {
            source: self.next.clone(),
            target: self.first.clone(),
            fields: Fields {
                relation_type: " 续作 ".into(),
                description: "十年后".into(),
            },
        })
    }
}
#[test]
fn work_endpoints_are_immutable_while_history_and_reciprocal_links_survive() {
    let mut f = Setup::new();
    let request = f.link();
    let stale = f.link();
    let created = f.submit(&request).unwrap();
    let key = created.id;
    assert!(!created.replayed);
    assert_eq!(created.directory.links[0].relation_type, "续作");
    assert_eq!(f.submit(&stale).err().as_deref(), Some(STALE));
    let duplicate = f.link();
    assert_eq!(f.submit(&duplicate).err().as_deref(), Some(DUPLICATE));
    let mut reverse = f.link();
    if let Edit::Create { source, target, .. } = &mut reverse.edit {
        std::mem::swap(source, target);
    }
    assert_eq!(f.submit(&reverse).unwrap().directory.links.len(), 2);
    let update = f.request(Edit::Update {
        id: key.clone(),
        fields: Fields {
            relation_type: "改编自".into(),
            description: "海岛篇".into(),
        },
    });
    assert_eq!(
        f.submit(&update)
            .unwrap()
            .directory
            .find(&key)
            .unwrap()
            .revision,
        2
    );
    let retire = f.request(Edit::Retire { id: key.clone() });
    let hidden = f.submit(&retire).unwrap();
    assert!(hidden.directory.find(&key).unwrap().retired);
    let replay = f.submit(&request).unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.id, key);
    assert!(replay.directory.find(&key).unwrap().retired);
    let restore = f.request(Edit::Restore { id: key.clone() });
    let active = f.submit(&restore).unwrap();
    let row = active.directory.find(&key).unwrap();
    assert!(!row.retired);
    assert_eq!(row.description, "海岛篇");
    assert_eq!(row.revision, 4);
    assert_eq!(f.db.query_row("SELECT COUNT(*) FROM edit_operations WHERE target_type='work_relation' AND target_id=?1",[&key],|r| r.get::<_,i64>(0)).unwrap(),4);
    assert_eq!(
        f.db.query_row(
            "SELECT COUNT(*) FROM works WHERE revision=1 AND deleted_at IS NULL",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
}
#[test]
fn reject_invalid_or_archived_endpoints_and_fail_closed_on_ambiguous_receipt() {
    let mut f = Setup::new();
    let mut foreign = f.link();
    foreign.project_id = id();
    assert_eq!(f.submit(&foreign).err().as_deref(), Some(SCOPE));
    for other in [f.first.clone(), id()] {
        let mut req = f.link();
        if let Edit::Create { source, .. } = &mut req.edit {
            *source = other;
        }
        assert_eq!(f.submit(&req).err().as_deref(), Some(SCOPE));
    }
    let mut invalid = f.link();
    if let Edit::Create { fields, .. } = &mut invalid.edit {
        fields.relation_type = "\n".into();
    }
    assert_eq!(f.submit(&invalid).err().as_deref(), Some(INVALID));
    let creation = f.link();
    let id_saved = f.submit(&creation).unwrap().id;
    assert!(commit(&mut f.db, &f.project, &id(), &creation).is_err());
    let stale = f.request(Edit::Retire {
        id: id_saved.clone(),
    });
    f.db.execute(
        "UPDATE works SET revision=revision+1, archived_at=updated_at WHERE id=?1",
        [&f.next],
    )
    .unwrap();
    assert_eq!(f.submit(&stale).err().as_deref(), Some(STALE));
    let retire = f.request(Edit::Retire {
        id: id_saved.clone(),
    });
    assert!(
        f.submit(&retire)
            .unwrap()
            .directory
            .find(&id_saved)
            .unwrap()
            .retired
    );
    let restore = f.request(Edit::Restore {
        id: id_saved.clone(),
    });
    assert_eq!(f.submit(&restore).err().as_deref(), Some(SCOPE));
    let again = f.link();
    assert_eq!(f.submit(&again).err().as_deref(), Some(SCOPE));
    f.db.execute("UPDATE edit_operations SET target_id=?1 WHERE target_id=?2 AND target_type='work_relation'",
        params![id(),id_saved]).unwrap();
    assert!(f.submit(&creation).is_err());
}
#[test]
fn receipt_fault_leaves_no_relation_and_permits_identical_retry() {
    let mut f = Setup::new();
    let r = f.link();
    f.db.execute_batch("CREATE TEMP TRIGGER stop_receipt BEFORE INSERT ON command_receipts BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;").unwrap();
    assert!(f.submit(&r).is_err());
    assert!(load(&f.db, &f.project, &f.doc).unwrap().links.is_empty());
    f.db.execute_batch("DROP TRIGGER stop_receipt").unwrap();
    assert_eq!(f.submit(&r).unwrap().directory.links.len(), 1);
    assert!(f.submit(&r).unwrap().replayed);
}
