//! ADR-006. All table identifiers are static, never supplied by a renderer.
//! Search and insert share the same active-project and revision projection.
use super::*;

const PAGE: usize = 40;
struct Source {
    kind: &'static str,
    links: &'static str,
    column: &'static str,
    scope: Option<&'static str>,
    targets: &'static str,
}
const SOURCES:&[Source]=&[
    Source{kind:"storyNode",links:"asset_story_node_links",column:"node_id",scope:Some("work_id"),
      targets:"SELECT t.id,w.name||' / '||t.title AS title,t.revision AS revision,t.work_id AS parent
           FROM story_nodes t JOIN works w ON w.id=t.work_id AND w.structure_template_id=t.template_id
           JOIN structure_templates f ON f.id=t.template_id AND f.project_id=w.project_id AND f.status='active' AND f.deleted_at IS NULL
           WHERE w.project_id=?1 AND w.archived_at IS NULL AND w.deleted_at IS NULL AND t.deleted_at IS NULL AND t.status<>'archived'"},
    Source{kind:"storyEvent",links:"asset_story_event_links",column:"event_id",scope:None,
      targets:"SELECT t.id,t.title AS title,t.revision AS revision,NULL AS parent
           FROM story_events t  WHERE t.project_id=?1 AND t.deleted_at IS NULL AND t.status<>'archived'"},
    Source{kind:"character",links:"asset_character_links",column:"character_id",scope:None,
      targets:"SELECT t.id,t.name AS title,t.revision AS revision,NULL AS parent
           FROM characters t  WHERE t.project_id=?1 AND t.deleted_at IS NULL AND t.status<>'archived'"},
    Source{kind:"loreEntity",links:"asset_lore_entity_links",column:"lore_entity_id",scope:None,
      targets:"SELECT t.id,t.name||' · '||t.entity_type AS title,t.revision AS revision,NULL AS parent
           FROM lore_entities t  WHERE t.project_id=?1 AND t.deleted_at IS NULL AND t.status<>'archived'"},
    Source{kind:"boardItem",links:"asset_board_item_links",column:"board_item_id",scope:Some("board_id"),
      targets:"SELECT t.id,v.title||' / '||coalesce(nullif(json_extract(t.display_json,'$.title'),''),'#'||(t.z_index+1)) AS title,v.revision AS revision,t.board_id AS parent
           FROM board_items t JOIN visual_boards v ON v.id=t.board_id AND v.project_id=t.project_id LEFT JOIN works w ON w.id=v.work_id WHERE v.project_id=?1 AND v.status='active' AND (v.work_id IS NULL OR (w.project_id=?1 AND w.archived_at IS NULL AND w.deleted_at IS NULL)) AND t.deleted_at IS NULL"},
];
fn source(kind: &str) -> Result<&'static Source, String> {
    SOURCES
        .iter()
        .find(|s| s.kind == kind)
        .ok_or_else(|| INVALID.into())
}

// Shared static target projection for the map and asset reference services.
pub(crate) fn target_projection(kind: &str) -> Result<&'static str, String> {
    Ok(source(kind)?.targets)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Query {
    pub project_id: String,
    pub document_id: String,
    pub target_type: String,
    pub query: String,
    pub after_id: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Target {
    pub id: String,
    pub title: String,
    pub revision: i64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Matches {
    pub items: Vec<Target>,
    pub next_after_id: Option<String>,
}
pub(crate) fn search(db: &Connection, project: &str, request: &Query) -> Result<Matches, String> {
    require(
        project == request.project_id
            && ids::valid_id(project)
            && ids::valid_id(&request.document_id),
        SCOPE,
    )?;
    require(
        text(&request.query, 160) && request.after_id.as_deref().is_none_or(ids::valid_id),
        INVALID,
    )?;
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    check_document(&tx, project, &request.document_id)?;
    let source = source(&request.target_type)?;
    let mut items = {
        let mut statement=tx.prepare_cached(&format!(
        "SELECT id,title,revision FROM ({}) WHERE id>?2 AND (instr(lower(title),lower(?3))>0 OR id=?3) ORDER BY id LIMIT ?4",
        source.targets)).map_err(save::sql_error)?;
        statement
            .query_map(
                params![
                    project,
                    request.after_id.as_deref().unwrap_or_default(),
                    request.query.trim(),
                    (PAGE + 1) as i64
                ],
                |row| {
                    Ok(Target {
                        id: row.get(0)?,
                        title: row.get(1)?,
                        revision: row.get(2)?,
                    })
                },
            )
            .map_err(save::sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(save::sql_error)?
    };
    let more = items.len() > PAGE;
    items.truncate(PAGE);
    require(
        items.iter().all(|t| {
            ids::valid_id(&t.id)
                && name(&t.title, 1024)
                && (1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&t.revision)
        }),
        SCOPE,
    )?;
    let next_after_id = items.last().filter(|_| more).map(|t| t.id.clone());
    tx.commit().map_err(save::sql_error)?;
    Ok(Matches {
        items,
        next_after_id,
    })
}

// Old work/document references deliberately continue to follow logical assets.
// Story references pin an exact immutable version, even if a newer one arrives.
pub(super) fn unions(_db: &Connection) -> Result<String, String> {
    let mut sql=String::from("SELECT id,project_id,asset_id,work_id AS target_id,'work' AS target_type,usage_role,deleted_at,
      NULL AS version_id,NULL AS target_revision,NULL AS linked_title,NULL AS current_revision FROM asset_work_links
      UNION ALL SELECT id,project_id,asset_id,document_id,'document',usage_role,deleted_at,NULL,NULL,NULL,NULL FROM asset_document_links");
    // Upgrade fixtures import the original image while paused on 020/021.
    // Only test those old databases against the projection that existed then.
    // A current database missing any 023 table must fail closed, even in tests.
    #[cfg(test)]
    if _db
        .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
        .map_err(save::sql_error)?
        < 23
    {
        return Ok(sql);
    }
    for s in SOURCES {
        sql.push_str(&format!(" UNION ALL SELECT l.id,l.project_id,l.asset_id,l.{},'{}',l.usage_role,l.deleted_at,
        l.version_id,l.target_revision,t.title,t.revision FROM {} l LEFT JOIN ({}) t ON t.id=l.{} AND l.project_id=?1",
        s.column,s.kind,s.links,s.targets,s.column));
    }
    Ok(sql)
}

pub(super) fn insert(
    db: &Connection,
    project: &str,
    reference: &Reference,
    now: i64,
    verify: impl Fn(&Physical) -> Result<(), String>,
) -> Result<Value, String> {
    let s = source(&reference.target_type)?;
    let version = reference
        .version_id
        .as_deref()
        .filter(|v| ids::valid_id(v))
        .ok_or(INVALID)?;
    let revision = reference
        .target_revision
        .filter(|v| (1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(v))
        .ok_or(INVALID)?;
    let (_, physical) = resolve(db, project, &reference.asset_id, Some(version))?;
    let scope = s.scope.map_or(String::new(), |v| format!(",{v}"));
    let parent = if s.scope.is_some() { ",parent" } else { "" };
    let sql=format!("INSERT INTO {}(project_id,id,asset_id,version_id,{},target_revision,usage_role,created_at{scope})
        SELECT ?1,?2,?3,?4,id,revision,?7,?8{parent} FROM ({}) WHERE id=?5 AND revision=?6",s.links,s.column,s.targets);
    // File identity is pinned by Project through the transaction and its receipt.
    verify(&physical)?;
    write(
        db,
        &sql,
        params![
            project,
            reference.id,
            reference.asset_id,
            version,
            reference.target_id,
            revision,
            reference.usage_role.trim(),
            now
        ],
    )?;
    Ok(
        json!({"id":reference.id,"assetId":reference.asset_id,"versionId":version,
        "targetType":reference.target_type,"targetId":reference.target_id,"targetRevision":revision,"usageRole":reference.usage_role.trim()}),
    )
}

pub(super) fn retire(
    db: &Connection,
    project: &str,
    id: &str,
    kind: &str,
    now: i64,
) -> Result<(), String> {
    let s = source(kind)?;
    write(
        db,
        &format!(
            "UPDATE {} SET deleted_at=max(created_at,?1) WHERE project_id=?2 AND id=?3 AND deleted_at IS NULL",
            s.links
        ),
        params![now, project, id],
    )
}
