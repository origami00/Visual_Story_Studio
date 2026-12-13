//! D01 relationship metadata only. A link never copies a manuscript or changes
//! either work's title, status, revisions, template or registered identity.
use crate::{
    ids,
    save::{Command, Effect, require_one, sql_error},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

#[cfg(test)]
mod tests;

const SCOPE: &str = "WORK_RELATION_SCOPE";
const STALE: &str = "WORK_RELATION_CONFLICT";
const INVALID: &str = "WORK_RELATION_INVALID";
const DUPLICATE: &str = "WORK_RELATION_EXISTS";
const SUBJECT: &str = "work_relation";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Work {
    id: String,
    title: String,
    archived: bool,
    revision: i64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Link {
    id: String,
    source: String,
    target: String,
    relation_type: String,
    description: String,
    revision: i64,
    updated_at: i64,
    retired: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Directory {
    project_id: String,
    snapshot: String,
    works: Vec<Work>,
    links: Vec<Link>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Fields {
    relation_type: String,
    description: String,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Edit {
    Create {
        source: String,
        target: String,
        fields: Fields,
    },
    Update {
        id: String,
        fields: Fields,
    },
    Retire {
        id: String,
    },
    Restore {
        id: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    document_id: String,
    expected_snapshot: String,
    command_id: String,
    edit: Edit,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Saved {
    directory: Directory,
    id: String,
    replayed: bool,
}

fn context(db: &Connection, project: &str, document: &str) -> Result<(), String> {
    if !ids::valid_id(project)|| !ids::valid_id(document) ||
       !db.query_row("SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
          JOIN projects p ON p.id=w.project_id WHERE d.id=?2 AND p.id=?1 AND p.deleted_at IS NULL
          AND w.archived_at IS NULL AND w.deleted_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived')",
          [project,document],|r|r.get::<_,bool>(0)).map_err(sql_error)?{
        return Err(SCOPE.into());
    }
    Ok(())
}

fn directory(db: &Connection, project: &str) -> Result<Directory, String> {
    let works = db
        .prepare_cached(
            "SELECT id,name,archived_at IS NOT NULL,revision FROM works
        WHERE project_id=?1 AND deleted_at IS NULL ORDER BY name,id",
        )
        .map_err(sql_error)?
        .query_map([project], |r| {
            Ok(Work {
                id: r.get(0)?,
                title: r.get(1)?,
                archived: r.get(2)?,
                revision: r.get(3)?,
            })
        })
        .map_err(sql_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_error)?;
    let links=db.prepare_cached("SELECT r.id,r.source_work_id,r.target_work_id,r.relation_type,r.description,
         r.revision,r.updated_at,r.deleted_at IS NOT NULL FROM work_relations r
         JOIN works a ON a.id=r.source_work_id AND a.project_id=r.project_id AND a.deleted_at IS NULL
         JOIN works b ON b.id=r.target_work_id AND b.project_id=r.project_id AND b.deleted_at IS NULL
         WHERE r.project_id=?1 ORDER BY r.updated_at DESC,r.id").map_err(sql_error)?
        .query_map([project], |r| Ok(Link{id:r.get(0)?,source:r.get(1)?,target:r.get(2)?,relation_type:r.get(3)?,description:r.get(4)?,
            revision:r.get(5)?,updated_at:r.get(6)?,retired:r.get(7)?})).map_err(sql_error)?
        .collect::<Result<Vec<_>,_>>().map_err(sql_error)?;
    let safe = |v: i64| (1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&v);
    if works
        .iter()
        .any(|w| !ids::valid_id(&w.id) || !safe(w.revision))
        || links.iter().any(|r| {
            !ids::valid_id(&r.id)
                || !safe(r.revision)
                || !(0..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&r.updated_at)
        })
    {
        return Err(SCOPE.into());
    }
    // Cover both endpoint revisions, archived state and all relation versions.
    let digest = serde_json::to_vec(&(project, &works, &links)).map_err(|_| INVALID)?;
    let snapshot = format!("{:x}", Sha256::digest(digest));
    Ok(Directory {
        project_id: project.into(),
        snapshot,
        works,
        links,
    })
}

pub(crate) fn load(db: &Connection, project: &str, document: &str) -> Result<Directory, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    context(&tx, project, document)?;
    let data = directory(&tx, project)?;
    tx.commit().map_err(sql_error)?;
    Ok(data)
}

impl Fields {
    fn normalized(&self) -> Result<(String, String), String> {
        let name = self.relation_type.trim();
        if !(1..=100).contains(&name.chars().count())
            || self.relation_type.chars().any(char::is_control)
            || self.description.chars().count() > 4000
            || self
                .description
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
        {
            return Err(INVALID.into());
        }
        Ok((name.into(), self.description.clone()))
    }
}

impl Directory {
    fn find(&self, id: &str) -> Result<&Link, String> {
        self.links
            .iter()
            .find(|v| v.id == id)
            .ok_or_else(|| SCOPE.into())
    }
    fn validate(&self, row: &Link) -> Result<(), String> {
        if row.source == row.target
            || ![&row.source, &row.target].iter().all(|id| {
                self.works
                    .iter()
                    .any(|w| &w.id == *id && (!w.archived || row.retired))
            })
        {
            return Err(SCOPE.into());
        }
        if !row.retired
            && self.links.iter().any(|r| {
                !r.retired
                    && r.id != row.id
                    && r.source == row.source
                    && r.target == row.target
                    && r.relation_type == row.relation_type
            })
        {
            return Err(DUPLICATE.into());
        }
        Ok(())
    }
    fn plan(&self, edit: &Edit) -> Result<(Option<&Link>, Link), String> {
        let now = ids::now_ms();
        match edit {
            Edit::Create {
                source,
                target,
                fields,
            } => {
                let (relation_type, description) = fields.normalized()?;
                Ok((
                    None,
                    Link {
                        id: ids::new_id()?,
                        source: source.clone(),
                        target: target.clone(),
                        relation_type,
                        description,
                        revision: 1,
                        updated_at: now,
                        retired: false,
                    },
                ))
            }
            Edit::Update { id, .. } | Edit::Retire { id } | Edit::Restore { id } => {
                let old = self.find(id)?;
                if old.retired != matches!(edit, Edit::Restore { .. })
                    || old.revision >= serde_jcs::MAX_SAFE_INTEGER as i64
                    || old.updated_at >= serde_jcs::MAX_SAFE_INTEGER as i64
                {
                    return Err(STALE.into());
                }
                let mut next = old.clone();
                next.revision += 1;
                next.updated_at = now.max(old.updated_at + 1);
                next.retired = matches!(edit, Edit::Retire { .. });
                if let Edit::Update { fields, .. } = edit {
                    (next.relation_type, next.description) = fields.normalized()?;
                    if next.relation_type == old.relation_type
                        && next.description == old.description
                    {
                        return Err(INVALID.into());
                    }
                }
                Ok((Some(old), next))
            }
        }
    }
}

pub(crate) fn commit(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Request,
) -> Result<Saved, String> {
    if request.project_id != project {
        return Err(SCOPE.into());
    }
    let (kind, record) = match &request.edit {
        Edit::Create { .. } => ("work_relation.create", None),
        Edit::Update { id, .. } => ("work_relation.update", Some(id.as_str())),
        Edit::Retire { id } => ("work_relation.retire", Some(id.as_str())),
        Edit::Restore { id } => ("work_relation.restore", Some(id.as_str())),
    };
    let command = Command::new(project, actor, &request.command_id, kind, json!(request))?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    context(&tx, project, &request.document_id)?;
    let data = directory(&tx, project)?;
    if let Some(receipt) = command.replay_scoped(&tx, &request.document_id, SUBJECT, record)? {
        let id = receipt["recordId"].as_str().ok_or("HISTORY_INVALID")?;
        let row = data.find(id)?;
        if receipt["source"] != row.source
            || receipt["target"] != row.target
            || record.is_some_and(|v| v != id)
            || receipt["revision"]
                .as_i64()
                .is_none_or(|v| v < 1 || v > row.revision)
        {
            return Err("HISTORY_INVALID".into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(Saved {
            directory: data,
            id: id.into(),
            replayed: true,
        });
    }
    if request.expected_snapshot != data.snapshot {
        return Err(STALE.into());
    }
    let (prior, row) = data.plan(&request.edit)?;
    data.validate(&row)?;
    if let Some(old) = prior {
        require_one(tx.execute(
            "UPDATE work_relations SET relation_type=?1,description=?2,revision=?3,
            updated_at=?4,deleted_at=?5 WHERE id=?6 AND project_id=?7 AND revision=?8",
            params![
                row.relation_type,
                row.description,
                row.revision,
                row.updated_at,
                row.retired.then_some(row.updated_at),
                row.id,
                project,
                old.revision
            ],
        ))?;
    } else {
        require_one(tx.execute(
            "INSERT INTO work_relations(id,project_id,source_work_id,target_work_id,
            relation_type,description,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",
            params![
                row.id,
                project,
                row.source,
                row.target,
                row.relation_type,
                row.description,
                row.updated_at
            ],
        ))?;
    }
    let updated = directory(&tx, project)?;
    let effect = Effect {
        group: ids::new_id()?,
        result: json!({"recordId":row.id,"revision":row.revision,"source":row.source,"target":row.target}),
        forward: json!(row),
        inverse: json!(prior),
    };
    command.commit_scoped(
        tx,
        &request.document_id,
        SUBJECT,
        &row.id,
        row.updated_at,
        effect,
    )?;
    Ok(Saved {
        directory: updated,
        id: row.id,
        replayed: false,
    })
}
