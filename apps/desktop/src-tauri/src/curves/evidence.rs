//! Read-only evidence for the direct sampling slots in one Work's curve.
//! The source scene remains distinct from its enclosing sample. An arc is
//! always Work-scoped; no arc stage or score is inferred from a presentation.
use super::{CORRUPT, INVALID, MISSING, ids, sql, store};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Evidence {
    project_id: String,
    document_id: String,
    work_id: String,
    series_id: String,
    character_id: Option<String>,
    curve_revision: i64,
    structure_revision: i64,
    people: Vec<Person>,
    samples: Vec<Slot>,
    arcs: Vec<Arc>,
}
#[derive(Serialize)]
struct Person {
    id: String,
    name: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Slot {
    archived: bool,
    node_id: String,
    title: String,
    point_id: Option<String>,
    items: Vec<Item>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    kind: String,
    id: String,
    node_id: String,
    node_title: String,
    title: String,
    detail: String,
    event_id: Option<String>,
    character_id: Option<String>,
    person_name: Option<String>,
    presentation_id: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Arc {
    id: String,
    character_id: String,
    person_name: String,
    arc_type: String,
    version: i64,
    initial_state: String,
    final_state: String,
    transformation_direction: String,
}

fn rows<T>(
    db: &Connection,
    statement: &str,
    args: impl rusqlite::Params,
    row: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, String> {
    db.prepare_cached(statement)
        .map_err(sql)?
        .query_map(args, row)
        .map_err(sql)?
        .collect::<rusqlite::Result<_>>()
        .map_err(sql)
}

const FACTS:&str="WITH RECURSIVE tree(slot,id,title) AS (
    SELECT n.id,n.id,n.title FROM story_nodes n WHERE n.parent_id=?3 AND n.work_id=?2 AND n.status<>'archived' AND n.deleted_at IS NULL
    UNION SELECT t.slot,n.id,n.title FROM tree t JOIN story_nodes n ON n.parent_id=t.id AND n.work_id=?2 AND n.status<>'archived' AND n.deleted_at IS NULL
), presented AS (
    SELECT t.slot,t.id node,t.title scene,p.id presentation,p.event_id,e.title event,p.presentation_type,p.reveal_order,p.description,
        c.id viewpoint,c.name person
    FROM tree t JOIN event_presentations p ON p.node_id=t.id AND p.work_id=?2 AND p.project_id=?1 AND p.deleted_at IS NULL
    JOIN event_work_links u ON u.id=p.event_work_link_id AND u.project_id=p.project_id AND u.work_id=p.work_id AND u.event_id=p.event_id AND u.status='active'
    JOIN story_events e ON e.id=p.event_id AND e.project_id=p.project_id AND e.status='active' AND e.deleted_at IS NULL
    LEFT JOIN characters c ON c.id=p.viewpoint_character_id AND c.project_id=p.project_id AND c.status<>'archived' AND c.deleted_at IS NULL
)
SELECT slot,'eventPresentation' kind,presentation id,node,scene,event AS title,
       presentation_type||' · 揭示次序 '||reveal_order||CASE WHEN description='' THEN '' ELSE ' · '||description END AS detail,
       event_id,viewpoint AS character_id,person,presentation,reveal_order AS ordinal
FROM presented
UNION ALL SELECT t.slot,'sceneCharacter',s.id,t.id,t.title,c.name,s.description,NULL,c.id,c.name,NULL,s.created_at
    FROM tree t JOIN story_node_character_links s ON s.node_id=t.id AND s.work_id=?2 AND s.project_id=?1 AND s.deleted_at IS NULL
    JOIN character_work_links k ON k.id=s.character_work_link_id AND k.work_id=s.work_id AND k.project_id=s.project_id AND k.character_id=s.character_id AND k.status='active'
    JOIN characters c ON c.id=k.character_id AND c.project_id=k.project_id AND c.status<>'archived' AND c.deleted_at IS NULL
UNION ALL SELECT p.slot,'stateChange',s.id,p.node,p.scene,st.state_name,
    s.before_value_json||' → '||s.after_value_json||' · '||p.event||' · '||p.presentation_type||'（揭示次序 '||p.reveal_order||'）'||CASE WHEN s.change_description='' THEN '' ELSE ' · '||s.change_description END,
    s.event_id,c.id,c.name,p.presentation,p.reveal_order
    FROM presented p JOIN state_changes s ON s.event_id=p.event_id AND s.project_id=?1
    JOIN character_states st ON st.id=s.state_id AND st.character_id=s.character_id AND st.project_id=s.project_id AND st.deleted_at IS NULL
    JOIN characters c ON c.id=st.character_id AND c.project_id=st.project_id AND c.status<>'archived' AND c.deleted_at IS NULL
ORDER BY slot,node,kind,ordinal,id,presentation";

pub(crate) fn load(
    db: &Connection,
    project: &str,
    document: &str,
    work: &str,
    series: &str,
    person: Option<&str>,
) -> Result<Evidence, String> {
    if !ids::valid_id(series) || person.is_some_and(|p| !ids::valid_id(p)) {
        return Err(INVALID.into());
    }
    let tx = db.unchecked_transaction().map_err(sql)?;
    let (curve_revision, structure_revision, _, _) = store::context(&tx, project, document, work)?;
    let schema: i64 = tx
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql)?;
    if schema < 19 {
        return Err("此项目尚未启用场景呈现与人物出场记录，升级项目后可读取采样证据。".into());
    }
    let parent:String=tx.query_row("SELECT s.parent_node_id FROM curve_series s JOIN curve_definitions d ON d.id=s.curve_definition_id AND d.project_id=s.project_id
        WHERE s.project_id=?1 AND s.work_id=?2 AND s.id=?3 AND s.deleted_at IS NULL AND d.deleted_at IS NULL",params![project,work,series],|r|r.get(0)).optional().map_err(sql)?.ok_or(MISSING)?;
    let reachable:bool=tx.query_row("WITH RECURSIVE path(id,parent_id) AS (
        SELECT id,parent_id FROM story_nodes WHERE id=?1 AND work_id=?2 AND status<>'archived' AND deleted_at IS NULL
        UNION SELECT n.id,n.parent_id FROM path a JOIN story_nodes n ON n.id=a.parent_id AND n.work_id=?2 AND n.status<>'archived' AND n.deleted_at IS NULL)
        SELECT EXISTS(SELECT 1 FROM path WHERE parent_id IS NULL)",(&parent,work),|r|r.get(0)).map_err(sql)?;
    if !reachable {
        return Err(MISSING.into());
    }
    // D08 physically removes a slot through deleted_at. A legacy business status
    // can archive an otherwise present slot; preserve its exact axis/score and
    // exclude all scene evidence below it through the active tree in FACTS.
    let mut samples=rows(&tx,"SELECT n.id,n.title,p.id,n.status='archived' FROM story_nodes n LEFT JOIN curve_points p ON p.node_id=n.id AND p.work_id=n.work_id AND p.series_id=?3
        WHERE n.work_id=?1 AND n.parent_id=?2 AND n.deleted_at IS NULL ORDER BY n.sort_order,n.id",params![work,parent,series],|r|Ok(Slot{archived:r.get(3)?,node_id:r.get(0)?,title:r.get(1)?,point_id:r.get(2)?,items:vec![]}))?;
    let by_id: HashMap<_, _> = samples
        .iter()
        .enumerate()
        .map(|(i, s)| (s.node_id.clone(), i))
        .collect();
    let facts = rows(&tx, FACTS, params![project, work, parent], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Item {
                kind: r.get(1)?,
                id: r.get(2)?,
                node_id: r.get(3)?,
                node_title: r.get(4)?,
                title: r.get(5)?,
                detail: r.get(6)?,
                event_id: r.get(7)?,
                character_id: r.get(8)?,
                person_name: r.get(9)?,
                presentation_id: r.get(10)?,
            },
        ))
    })?;
    let mut people:HashMap<String,String>=rows(&tx,"SELECT c.id,c.name FROM character_work_links k JOIN characters c ON c.id=k.character_id AND c.project_id=k.project_id
        WHERE k.project_id=?1 AND k.work_id=?2 AND k.status='active' AND c.status<>'archived' AND c.deleted_at IS NULL",(project,work),|r|Ok((r.get(0)?,r.get(1)?)))?.into_iter().collect();
    let mut arcs=rows(&tx,"SELECT a.id,c.id,c.name,a.arc_type,a.revision,a.initial_state,a.final_state,a.transformation_direction
        FROM character_arcs a JOIN characters c ON c.id=a.character_id AND c.project_id=a.project_id
        WHERE a.project_id=?1 AND a.work_id=?2 AND a.deleted_at IS NULL AND c.deleted_at IS NULL AND c.status<>'archived' ORDER BY c.name,a.id",(project,work),|r|Ok(Arc{
            id:r.get(0)?,character_id:r.get(1)?,person_name:r.get(2)?,arc_type:r.get(3)?,version:r.get(4)?,initial_state:r.get(5)?,final_state:r.get(6)?,transformation_direction:r.get(7)?}))?;
    for a in &arcs {
        people.insert(a.character_id.clone(), a.person_name.clone());
    }
    let mut scoped_presentations = HashSet::new();
    for (_, item) in &facts {
        if let (Some(id), Some(name)) = (&item.character_id, &item.person_name) {
            people.insert(id.clone(), name.clone());
            if Some(id.as_str()) == person
                && let Some(p) = &item.presentation_id
            {
                scoped_presentations.insert(p.clone());
            }
        }
    }
    if person.is_some_and(|p| !people.contains_key(p)) {
        return Err(MISSING.into());
    }
    for (slot, item) in facts {
        if person.is_none()
            || item.character_id.as_deref() == person
            || (item.kind == "eventPresentation" && scoped_presentations.contains(&item.id))
        {
            samples[*by_id.get(&slot).ok_or(CORRUPT)?].items.push(item);
        }
    }
    if let Some(p) = person {
        arcs.retain(|a| a.character_id == p);
    }
    let mut people: Vec<_> = people
        .into_iter()
        .map(|(id, name)| Person { id, name })
        .collect();
    people.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    tx.commit().map_err(sql)?;
    Ok(Evidence {
        project_id: project.into(),
        document_id: document.into(),
        work_id: work.into(),
        series_id: series.into(),
        character_id: person.map(str::to_owned),
        curve_revision,
        structure_revision,
        people,
        samples,
        arcs,
    })
}
