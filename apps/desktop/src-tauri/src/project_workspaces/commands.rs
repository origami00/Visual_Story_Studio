use super::*;
use crate::save::{Command, Effect, require_one};
use rusqlite::TransactionBehavior;
use serde::Deserialize;
use serde_json::{Value, json};

const DUPLICATE: &str = "WORKSPACE_NAME_TAKEN";
const SUBJECT: &str = "workspace";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Preset {
    name: String,
    profile: String,
    geometry: Geometry,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Edit {
    Create {
        name: String,
        description: String,
        preset: Preset,
    },
    Add {
        id: String,
        preset: Preset,
    },
    Select {
        id: String,
        layout: String,
    },
    Prefer {
        id: String,
    },
    Archive {
        id: String,
    },
    Restore {
        id: String,
    },
}
#[derive(Deserialize, Serialize)]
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
    layout_id: Option<String>,
    replayed: bool,
}

fn valid_title(name: &str) -> bool {
    !name.is_empty()&&name==name.trim()&&name.chars().count()<=80
        &&!name.chars().any(|c|c.is_control()||matches!(c,'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{feff}'))
}
fn unique_name(data: &Directory, name: &str) -> Result<(), String> {
    if !valid_title(name) {
        return Err(INVALID.into());
    }
    if data
        .spaces
        .iter()
        .any(|s| !s.archived && s.name.eq_ignore_ascii_case(name))
    {
        return Err(DUPLICATE.into());
    }
    Ok(())
}
fn add_layout(
    db: &Connection,
    project: &str,
    id: &str,
    preset: &Preset,
    now: i64,
    active: bool,
) -> Result<String, String> {
    if !valid_title(&preset.name)
        || !matches!(preset.profile.as_str(), "adaptive" | "single" | "multi")
    {
        return Err(INVALID.into());
    }
    preset.geometry.checked()?;
    if !preset.geometry.available(&mut Targets::new(db, project))? {
        return Err(BLOCKED.into());
    }
    let key = ids::new_id()?;
    let raw = serde_json::to_string(&preset.geometry).map_err(|_| INVALID)?;
    if raw.len() > 32768 {
        return Err(INVALID.into());
    }
    require_one(db.execute(
        "INSERT INTO workspace_layouts(id,workspace_id,layout_name,layout_json,layout_schema_version,
        screen_profile,is_active,created_at,updated_at) VALUES(?1,?2,?3,?4,1,?5,?6,?7,?7)",
        params![key,id,preset.name,raw,preset.profile,active,now]))?;
    Ok(key)
}

fn change_flag(
    db: &Connection,
    space: &Space,
    primary: bool,
    archived: bool,
    now: i64,
) -> Result<(), String> {
    if space.revision >= MAX || now <= space.updated_at {
        return Err(STALE.into());
    }
    require_one(db.execute(
        "UPDATE workspaces SET is_default=?1,deleted_at=?2,revision=revision+1,
      updated_at=?3 WHERE id=?4 AND scope='project' AND revision=?5",
        params![
            primary,
            archived.then_some(now),
            now,
            space.id,
            space.revision
        ],
    ))
}
fn set_active(
    db: &Connection,
    space: &Space,
    layout: &Layout,
    active: bool,
    now: i64,
) -> Result<(), String> {
    if layout.revision >= MAX || now <= layout.updated_at {
        return Err(STALE.into());
    }
    require_one(db.execute(
        "UPDATE workspace_layouts SET is_active=?1,revision=revision+1,
      updated_at=?2 WHERE id=?3 AND workspace_id=?4 AND revision=?5 AND is_active=?6",
        params![active, now, layout.id, space.id, layout.revision, !active],
    ))
}

impl Edit {
    fn subject(&self) -> (&'static str, Option<&str>) {
        match self {
            Self::Create { .. } => ("workspace.create", None),
            Self::Add { id, .. } => ("workspace.layout_add", Some(id)),
            Self::Select { id, .. } => ("workspace.layout_select", Some(id)),
            Self::Prefer { id } => ("workspace.prefer", Some(id)),
            Self::Archive { id } => ("workspace.archive", Some(id)),
            Self::Restore { id } => ("workspace.restore", Some(id)),
        }
    }
    fn apply(
        &self,
        db: &Connection,
        data: &Directory,
        now: i64,
    ) -> Result<(String, Option<String>), String> {
        let project = &data.project_id;
        if let Self::Create {
            name,
            description,
            preset,
        } = self
        {
            unique_name(data, name)?;
            if description.chars().count() > 1000
                || description
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
            {
                return Err(INVALID.into());
            }
            let id = ids::new_id()?;
            require_one(db.execute(
                "INSERT INTO workspaces(id,name,description,scope,project_id,is_default,
               created_at,updated_at) VALUES(?1,?2,?3,'project',?4,0,?5,?5)",
                params![id, name, description, project, now],
            ))?;
            let layout = add_layout(db, project, &id, preset, now, true)?;
            return Ok((id, Some(layout)));
        }
        let id = self.subject().1.ok_or(INVALID)?;
        let space = data.space(id)?;
        if space.archived != matches!(self, Self::Restore { .. }) {
            return Err(STALE.into());
        }
        let mut selected = None;
        let mut primary = space.primary;
        let mut archived = false;
        match self {
            Self::Create { .. } => return Err(INVALID.into()),
            Self::Add { preset, .. } => {
                if space
                    .layouts
                    .iter()
                    .any(|l| l.name.eq_ignore_ascii_case(&preset.name))
                {
                    return Err(DUPLICATE.into());
                }
                selected = Some(add_layout(db, project, id, preset, now, false)?);
            }
            Self::Select { layout, .. } => {
                let next = space.layout(layout)?;
                if next.active {
                    return Err(STALE.into());
                }
                if !next.available {
                    return Err(BLOCKED.into());
                }
                if let Some(old) = space.layouts.iter().find(|l| l.active) {
                    if old.geometry.is_none() {
                        return Err(BLOCKED.into());
                    }
                    set_active(db, space, old, false, now)?;
                }
                set_active(db, space, next, true, now)?;
                selected = Some(layout.clone());
            }
            Self::Prefer { .. } => {
                if space.primary {
                    return Err(STALE.into());
                }
                if !space.layouts.iter().any(|l| l.active && l.available) {
                    return Err(BLOCKED.into());
                }
                if let Some(old) = data.spaces.iter().find(|s| s.primary) {
                    change_flag(db, old, false, false, now)?
                }
                primary = true;
            }
            Self::Archive { .. } => {
                archived = true;
                primary = false
            }
            Self::Restore { .. } => unique_name(data, &space.name)?,
        }
        change_flag(db, space, primary, archived, now)?;
        Ok((id.into(), selected))
    }
}

fn state(data: &Directory, subject: &str) -> Value {
    let chosen = data.spaces.iter().find(|s| s.id == subject);
    let primary = data.spaces.iter().find(|s| s.primary);
    json!({"id":subject,"snapshot":data.snapshot,
        "primary":primary.map(|s|&s.id),
        "archived":chosen.map(|s|s.archived),
        "revision":chosen.map(|s|s.revision),
        "active":chosen.and_then(|s|s.layouts.iter().find(|l|l.active)).map(|l|&l.id)})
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
    let doc = &request.document_id;
    let (kind, expected_id) = request.edit.subject();
    let cmd = Command::new(project, actor, &request.command_id, kind, json!(request))?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let data = directory(&tx, project, doc)?;
    if let Some(receipt) = cmd.replay_scoped(&tx, doc, SUBJECT, expected_id)? {
        let id = receipt["recordId"].as_str().ok_or("HISTORY_INVALID")?;
        let space = data.space(id)?;
        let revision = receipt["revision"].as_i64().ok_or("HISTORY_INVALID")?;
        if expected_id.is_some_and(|k| k != id) || !(1..=space.revision).contains(&revision) {
            return Err("HISTORY_INVALID".into());
        }
        let layout_id = match &request.edit {
            Edit::Create { preset, .. } | Edit::Add { preset, .. } => {
                let l = space.layout(receipt["layoutId"].as_str().ok_or("HISTORY_INVALID")?)?;
                if l.name != preset.name
                    || l.profile != preset.profile
                    || json!(l.geometry) != json!(preset.geometry)
                {
                    return Err("HISTORY_INVALID".into());
                }
                Some(l.id.clone())
            }
            Edit::Select { layout, .. } if receipt["layoutId"] == *layout => {
                Some(space.layout(layout)?.id.clone())
            }
            Edit::Prefer { .. } | Edit::Archive { .. } | Edit::Restore { .. }
                if receipt["layoutId"].is_null() =>
            {
                None
            }
            _ => return Err("HISTORY_INVALID".into()),
        };
        tx.commit().map_err(sql_error)?;
        return Ok(Saved {
            directory: data,
            id: id.into(),
            layout_id,
            replayed: true,
        });
    }
    if data.snapshot != request.expected_snapshot {
        return Err(STALE.into());
    }
    let previous = data
        .spaces
        .iter()
        .flat_map(|s| std::iter::once(s.updated_at).chain(s.layouts.iter().map(|l| l.updated_at)))
        .max()
        .unwrap_or(0);
    if !(0..MAX).contains(&previous) {
        return Err(STALE.into());
    }
    let now = ids::now_ms().max(previous + 1);
    let (id, layout_id) = request.edit.apply(&tx, &data, now)?;
    let updated = directory(&tx, project, doc)?;
    let revision = updated.space(&id)?.revision;
    let effect = Effect {
        group: ids::new_id()?,
        result: json!({"recordId":id,"layoutId":layout_id,"revision":revision}),
        forward: state(&updated, &id),
        inverse: state(&data, &id),
    };
    cmd.commit_scoped(tx, doc, SUBJECT, &id, now, effect)?;
    Ok(Saved {
        directory: updated,
        id,
        layout_id,
        replayed: false,
    })
}
