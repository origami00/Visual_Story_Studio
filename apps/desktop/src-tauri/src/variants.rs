//! Node-scoped novel variants. References are read-only until explicit native
//! copy-on-write; presenting, owning, and deriving content remain separate.
use crate::{
    ids,
    save::{Command, Effect, require_one, sql_error},
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
mod primary_history;
pub(crate) use primary_history::record_demotion;

const INVALID: &str = "VARIANT_UNSUPPORTED";
const CONFLICT: &str = "REVISION_CONFLICT";
const BLOCK: &str = "vss.plain_text.v1";
const MAX: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Variant {
    pub id: String,
    pub node_id: String,
    pub work_id: String,
    pub project_id: String,
    pub name: String,
    pub revision: i64,
    pub node_revision: i64,
    pub is_primary: bool,
    pub text: String,
    pub reference: bool,
    pub block_id: String,
    pub block_revision: i64,
    pub owner_variant_id: String,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Node {
    pub id: String,
    pub title: String,
    pub revision: i64,
    pub variants: Vec<Variant>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub screenplays: Vec<crate::screenplay::node::Choice>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Create {
    pub project_id: String,
    pub work_id: String,
    pub node_id: String,
    pub expected_node_revision: i64,
    pub name: String,
    pub mode: String,
    pub source_variant_id: Option<String>,
    pub expected_source_revision: Option<i64>,
    pub expected_source_block_revision: Option<i64>,
    pub relation_type: Option<String>,
    pub command_id: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Edit {
    pub project_id: String,
    pub work_id: String,
    pub node_id: String,
    pub variant_id: String,
    pub expected_revision: i64,
    pub expected_block_revision: i64,
    pub text: String,
    pub copy_on_write: bool,
    pub restore_revision_id: Option<String>,
    pub command_id: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Primary {
    pub project_id: String,
    pub work_id: String,
    pub node_id: String,
    pub variant_id: String,
    pub expected_revision: i64,
    pub expected_node_revision: i64,
    pub previous_primary_id: Option<String>,
    pub expected_previous_revision: Option<i64>,
    pub command_id: String,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Relation {
    pub source_variant_id: String,
    pub target_variant_id: String,
    pub relation_type: String,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Catalog {
    pub nodes: Vec<Node>,
    pub relations: Vec<Relation>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Version {
    pub id: String,
    pub number: i64,
    pub kind: String,
    pub snapshot: Variant,
}
fn node(db: &Connection, project: &str, work: &str, id: &str) -> Result<i64, String> {
    if ![project, work, id].iter().all(|s| ids::valid_id(s)) {
        return Err(INVALID.into());
    }
    db.query_row("SELECT n.revision FROM story_nodes n JOIN works w ON w.id=n.work_id JOIN projects p ON p.id=w.project_id JOIN structure_levels l ON l.id=n.level_id AND l.template_id=n.template_id WHERE n.id=?1 AND w.id=?2 AND p.id=?3 AND n.deleted_at IS NULL AND w.deleted_at IS NULL AND w.archived_at IS NULL AND p.deleted_at IS NULL AND l.allow_text=1",params![id,work,project],|r|r.get(0)).optional().map_err(sql_error)?.filter(|n| (1..MAX).contains(n)).ok_or_else(||"TARGET_NOT_FOUND".into())
}
pub(crate) fn get(db: &Connection, project: &str, work: &str, id: &str) -> Result<Variant, String> {
    if !ids::valid_id(id) {
        return Err(INVALID.into());
    }
    let mut query=db.prepare("SELECT v.node_id,v.name,v.revision,v.is_primary,i.content_block_id,b.revision,b.content_json,i.inclusion_mode,b.owner_variant_id,
 (v.editor_type='novel' AND v.variant_type='novel' AND v.status IN ('draft','active')
 AND v.settings_json='{}' AND i.display_settings_json='{}' AND b.metadata_json='{}' AND i.parent_item_id IS NULL AND i.sort_order=0
 AND b.deleted_at IS NULL AND b.origin_document_id IS NULL AND b.owner_document_id IS NULL
 AND b.block_type='vss.plain_text.v1' AND t.category='text' AND t.is_container=0 AND t.schema_version=1 AND t.schema_json IS NULL
 AND ((i.inclusion_mode='owned' AND b.owner_variant_id=v.id) OR (i.inclusion_mode='reference' AND b.owner_variant_id<>v.id))
 AND (SELECT count(*) FROM content_variant_items WHERE variant_id=v.id)=1
 AND (SELECT count(*) FROM content_blocks WHERE owner_variant_id=v.id AND deleted_at IS NULL)=CASE WHEN i.inclusion_mode='owned' THEN 1 ELSE 0 END
 AND NOT EXISTS(SELECT 1 FROM document_items WHERE standalone_content_block_id=b.id)
 AND EXISTS(SELECT 1 FROM content_variants owner JOIN story_nodes n ON n.id=owner.node_id WHERE owner.id=b.owner_variant_id AND n.work_id=?2)) IS TRUE
 FROM content_variants v LEFT JOIN content_variant_items i ON i.variant_id=v.id
 LEFT JOIN content_blocks b ON b.id=i.content_block_id LEFT JOIN content_block_types t ON t.type_key=b.block_type
 WHERE v.id=?1 AND v.deleted_at IS NULL").map_err(sql_error)?;
    let mut rows = query.query(params![id, work]).map_err(sql_error)?;
    let row = rows.next().map_err(sql_error)?.ok_or("TARGET_NOT_FOUND")?;
    if !row.get::<_, bool>(9).map_err(sql_error)? {
        return Err(INVALID.into());
    }
    let node_id: String = row.get(0).map_err(sql_error)?;
    let revision = node(db, project, work, &node_id)?;
    let raw: String = row.get(6).map_err(sql_error)?;
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Body {
        text: String,
    }
    if !raw.trim_start().starts_with('{') {
        return Err(INVALID.into());
    }
    let text = serde_json::from_str::<Body>(&raw)
        .map_err(|_| INVALID)?
        .text;
    let variant = Variant {
        id: id.into(),
        node_id,
        work_id: work.into(),
        project_id: project.into(),
        name: row.get(1).map_err(sql_error)?,
        revision: row.get(2).map_err(sql_error)?,
        node_revision: revision,
        is_primary: row.get(3).map_err(sql_error)?,
        text,
        reference: row.get::<_, String>(7).map_err(sql_error)? == "reference",
        block_id: row.get(4).map_err(sql_error)?,
        block_revision: row.get(5).map_err(sql_error)?,
        owner_variant_id: row.get(8).map_err(sql_error)?,
    };
    if ids::title(&variant.name).is_err()
        || !ids::valid_id(&variant.block_id)
        || !ids::valid_id(&variant.owner_variant_id)
        || !(1..MAX).contains(&variant.revision)
        || !(1..MAX).contains(&variant.block_revision)
    {
        return Err(INVALID.into());
    }
    Ok(variant)
}
pub(crate) fn list(db: &Connection, project: &str, work: &str) -> Result<Catalog, String> {
    if !ids::valid_id(project) || !ids::valid_id(work) {
        return Err(INVALID.into());
    }
    let allowed:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM works w JOIN projects p ON p.id=w.project_id WHERE w.id=?1 AND p.id=?2 AND w.deleted_at IS NULL AND w.archived_at IS NULL AND p.deleted_at IS NULL)",params![work,project],|r|r.get(0)).map_err(sql_error)?;
    if !allowed {
        return Err("TARGET_NOT_FOUND".into());
    }
    let mut query=db.prepare("SELECT n.id,n.title,n.revision FROM story_nodes n JOIN structure_levels l ON l.id=n.level_id AND l.template_id=n.template_id WHERE n.work_id=?1 AND n.deleted_at IS NULL AND l.allow_text=1 ORDER BY n.created_at,n.id").map_err(sql_error)?;
    let raw = query
        .query_map([work], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .map_err(sql_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_error)?;
    let mut nodes = vec![];
    for (id, title, revision) in raw {
        node(db, project, work, &id)?;
        let mut query=db.prepare("SELECT id,variant_type='screenplay' AND editor_type='screenplay' FROM content_variants WHERE node_id=?1 AND deleted_at IS NULL AND status IN ('draft','active') ORDER BY created_at,id").map_err(sql_error)?;
        let ids = query
            .query_map([&id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?))
            })
            .map_err(sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql_error)?;
        let mut variants = Vec::new();
        let mut screenplays = Vec::new();
        for (variant, is_script) in ids {
            if is_script {
                screenplays.push(crate::screenplay::node::choice(db, &variant, &id)?);
            } else {
                variants.push(get(db, project, work, &variant)?);
            }
        }
        nodes.push(Node {
            screenplays,
            id,
            title,
            revision,
            variants,
        });
    }
    let mut query=db.prepare("SELECT r.source_variant_id,r.target_variant_id,r.relation_type FROM variant_relations r JOIN content_variants a ON a.id=r.source_variant_id JOIN story_nodes n ON n.id=a.node_id JOIN content_variants b ON b.id=r.target_variant_id JOIN story_nodes m ON m.id=b.node_id WHERE n.work_id=?1 AND m.work_id=?1 ORDER BY r.created_at,r.id").map_err(sql_error)?;
    let relations = query
        .query_map([work], |r| {
            Ok(Relation {
                source_variant_id: r.get(0)?,
                target_variant_id: r.get(1)?,
                relation_type: r.get(2)?,
            })
        })
        .map_err(sql_error)?
        .collect::<Result<_, _>>()
        .map_err(sql_error)?;
    Ok(Catalog { nodes, relations })
}
fn body(text: &str) -> String {
    json!({"text":text}).to_string()
}
fn insert_block(
    tx: &Transaction<'_>,
    variant: &str,
    text: &str,
    now: i64,
) -> Result<String, String> {
    let block = ids::new_id()?;
    tx.execute("INSERT INTO content_block_types(type_key,display_name,created_at,updated_at) VALUES(?1,'纯文本',?2,?2) ON CONFLICT(type_key) DO NOTHING",params![BLOCK,now]).map_err(sql_error)?;
    require_one(tx.execute("INSERT INTO content_blocks(id,origin_variant_id,owner_variant_id,block_type,content_json,created_at,updated_at) VALUES(?1,?2,?2,?3,?4,?5,?5)",params![block,variant,BLOCK,body(text),now]))?;
    Ok(block)
}

fn insert_item(
    tx: &Transaction<'_>,
    variant: &str,
    block: &str,
    mode: &str,
    now: i64,
) -> Result<(), String> {
    require_one(tx.execute(
        "INSERT INTO content_variant_items(id,variant_id,content_block_id,sort_order,inclusion_mode,created_at,updated_at)
         VALUES(?1,?2,?3,0,?4,?5,?5)", params![ids::new_id()?,variant,block,mode,now],
    ))
}

// The D02 link command owns the transaction and the explicit decision to
// create a blank primary draft. Its draft owns a separate block like any
// other blank variant, and the linked standalone chapter keeps its block.
pub(crate) fn insert_linked_primary(
    tx: &Transaction<'_>,
    node: &str,
    now: i64,
) -> Result<String, String> {
    let id = ids::new_id()?;
    require_one(tx.execute(
        "INSERT INTO content_variants(id,node_id,name,variant_type,editor_type,status,
            is_primary,settings_json,created_at,updated_at)
         VALUES(?1,?2,'正文','novel','novel','draft',1,'{}',?3,?3)",
        params![id, node, now],
    ))?;
    let block = insert_block(tx, &id, "", now)?;
    insert_item(tx, &id, &block, "owned", now)?;
    Ok(id)
}
pub(crate) fn capture(
    tx: &Transaction<'_>,
    variant: &Variant,
    transaction: &str,
    kind: &str,
    now: i64,
) -> Result<(), String> {
    let parent:Option<(String,i64)>=tx.query_row("SELECT id,revision_number FROM revisions WHERE subject_type='content_variant' AND subject_id=?1 ORDER BY revision_number DESC LIMIT 1",[&variant.id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql_error)?;
    let number = parent
        .as_ref()
        .map_or(Some(1), |p| p.1.checked_add(1))
        .filter(|n| (1..=MAX).contains(n))
        .ok_or("HISTORY_INVALID")?;
    if number >= MAX {
        return Err(INVALID.into());
    }
    let (item,origin):(String,String)=tx.query_row("SELECT i.id,b.origin_variant_id FROM content_variant_items i JOIN content_blocks b ON b.id=i.content_block_id WHERE i.variant_id=?1 AND b.id=?2",params![variant.id,variant.block_id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(sql_error)?;
    let raw = json!({"schema":"vss.variant_snapshot.v1","variant":variant,
      "item":{"id":item,"variantId":variant.id,"contentBlockId":variant.block_id,"sortOrder":0,"parentItemId":null,"inclusionMode":if variant.reference {"reference"}else{"owned"},"displaySettings":{}},
      "block":{"id":variant.block_id,"originVariantId":origin,"ownerVariantId":variant.owner_variant_id,"revision":variant.block_revision,"blockType":BLOCK}}).to_string();
    require_one(tx.execute("INSERT INTO revisions(id,environment_id,project_id,subject_type,subject_id,revision_number,parent_revision_id,transaction_id,revision_kind,operation_summary,snapshot_scope,snapshot_json,snapshot_hash,created_at) VALUES(?1,'development',?2,'content_variant',?3,?4,?5,?6,?7,'正文变体','aggregate',?8,?9,?10)",params![ids::new_id()?,variant.project_id,variant.id,number,parent.map(|p|p.0),transaction,kind,raw,format!("{:x}",Sha256::digest(raw.as_bytes())),now]))
}
pub(crate) fn history(
    db: &Connection,
    project: &str,
    work: &str,
    id: &str,
) -> Result<Vec<Version>, String> {
    history_rows(db, project, work, id, None)
}
pub(crate) fn history_version(
    db: &Connection,
    project: &str,
    work: &str,
    id: &str,
    history_id: &str,
) -> Result<Version, String> {
    if !ids::valid_id(history_id) {
        return Err("HISTORY_NOT_FOUND".into());
    }
    history_rows(db, project, work, id, Some(history_id))?
        .pop()
        .ok_or_else(|| "HISTORY_NOT_FOUND".into())
}
fn history_rows(
    db: &Connection,
    project: &str,
    work: &str,
    id: &str,
    history_id: Option<&str>,
) -> Result<Vec<Version>, String> {
    get(db, project, work, id)?;
    let mut query=db.prepare("SELECT id,revision_number,revision_kind,snapshot_json,snapshot_hash,transaction_id FROM revisions WHERE environment_id='development' AND project_id=?1 AND subject_type='content_variant' AND subject_id=?2 AND (?3 IS NULL OR id=?3) ORDER BY revision_number DESC").map_err(sql_error)?;
    let mut rows = query
        .query(params![project, id, history_id])
        .map_err(sql_error)?;
    let mut result = vec![];
    while let Some(row) = rows.next().map_err(sql_error)? {
        let raw: String = row.get(3).map_err(sql_error)?;
        let transaction: String = row.get(5).map_err(sql_error)?;
        if !crate::save::linked_history_transaction(
            db,
            project,
            "content_variant",
            id,
            &transaction,
        )? {
            let version: String = row.get(0).map_err(sql_error)?;
            primary_history::verify(db, project, work, id, &transaction, Some(&version))?;
        }
        let hash: String = row.get(4).map_err(sql_error)?;
        let value: Value = serde_json::from_str(&raw).map_err(|_| "HISTORY_INVALID")?;
        if hash != format!("{:x}", Sha256::digest(raw.as_bytes()))
            || value["schema"] != "vss.variant_snapshot.v1"
        {
            return Err("HISTORY_INVALID".into());
        }
        let snapshot: Variant =
            serde_json::from_value(value["variant"].clone()).map_err(|_| "HISTORY_INVALID")?;
        if snapshot.id != id
            || snapshot.project_id != project
            || snapshot.work_id != work
            || value["item"]["id"]
                .as_str()
                .is_none_or(|id| !ids::valid_id(id))
            || value["item"]["variantId"] != snapshot.id
            || value["item"]["contentBlockId"] != snapshot.block_id
            || value["item"]["sortOrder"] != 0
            || !value["item"]["parentItemId"].is_null()
            || value["item"]["inclusionMode"]
                != if snapshot.reference {
                    "reference"
                } else {
                    "owned"
                }
            || value["item"]["displaySettings"] != json!({})
            || value["block"]["id"] != snapshot.block_id
            || value["block"]["ownerVariantId"] != snapshot.owner_variant_id
            || value["block"]["revision"] != snapshot.block_revision
            || value["block"]["blockType"] != BLOCK
            || value["block"]["originVariantId"]
                .as_str()
                .is_none_or(|id| !ids::valid_id(id))
        {
            return Err("HISTORY_INVALID".into());
        }
        result.push(Version {
            id: row.get(0).map_err(sql_error)?,
            number: row.get(1).map_err(sql_error)?,
            kind: row.get(2).map_err(sql_error)?,
            snapshot,
        });
    }
    Ok(result)
}
pub(crate) fn create(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Create,
) -> Result<Variant, String> {
    if request.project_id != project
        || !["blank", "copy", "reference"].contains(&request.mode.as_str())
    {
        return Err(INVALID.into());
    }
    let name = ids::title(&request.name)?;
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        "variant.create",
        json!(request),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    if let Some(reply) = command.replay(&tx)? {
        let current = get(
            &tx,
            project,
            &request.work_id,
            reply["variant_id"].as_str().ok_or(INVALID)?,
        )?;
        if current.node_id != request.node_id {
            return Err(CONFLICT.into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(current);
    }
    if node(&tx, project, &request.work_id, &request.node_id)? != request.expected_node_revision {
        return Err(CONFLICT.into());
    }
    let source = if request.mode == "blank" {
        if request.source_variant_id.is_some()
            || request.expected_source_revision.is_some()
            || request.expected_source_block_revision.is_some()
            || request.relation_type.is_some()
        {
            return Err(INVALID.into());
        }
        None
    } else {
        let source = get(
            &tx,
            project,
            &request.work_id,
            request.source_variant_id.as_deref().ok_or(INVALID)?,
        )?;
        if Some(source.revision) != request.expected_source_revision
            || Some(source.block_revision) != request.expected_source_block_revision
        {
            return Err(CONFLICT.into());
        }
        Some(source)
    };
    let relation = match request.mode.as_str() {
        "reference"
            if request
                .relation_type
                .as_deref()
                .is_none_or(|r| r == "references") =>
        {
            "references"
        }
        "copy"
            if request.relation_type.as_deref().is_some_and(|r| {
                ["copied_from", "derived_from", "translated_from"].contains(&r)
            }) =>
        {
            request.relation_type.as_deref().unwrap()
        }
        "blank" => "",
        _ => return Err(INVALID.into()),
    };
    let source_point = if request.mode == "copy" {
        source
            .as_ref()
            .and_then(|v| origins::source_point(&tx, v).ok())
    } else {
        None
    };
    let id = ids::new_id()?;
    let now = ids::now_ms();
    let group = ids::new_id()?;
    require_one(tx.execute("INSERT INTO content_variants(id,node_id,name,created_at,updated_at) VALUES(?1,?2,?3,?4,?4)",params![id,request.node_id,name,now]))?;
    let block = if request.mode == "reference" {
        source.as_ref().ok_or(INVALID)?.block_id.clone()
    } else {
        insert_block(
            &tx,
            &id,
            source.as_ref().map_or("", |v| v.text.as_str()),
            now,
        )?
    };
    insert_item(
        &tx,
        &id,
        &block,
        if request.mode == "reference" {
            "reference"
        } else {
            "owned"
        },
        now,
    )?;
    let mut origin_relations = None;
    if let Some(source) = &source {
        let variant_relation_id = ids::new_id()?;
        require_one(tx.execute("INSERT INTO variant_relations(id,source_variant_id,target_variant_id,relation_type,created_at) VALUES(?1,?2,?3,?4,?5)",params![variant_relation_id,source.id,id,relation,now]))?;
        if request.mode == "copy" {
            let block_relation_id = ids::new_id()?;
            require_one(tx.execute("INSERT INTO content_block_relations(id,source_block_id,target_block_id,relation_type,operation_group_id,created_at) VALUES(?1,?2,?3,'copied_from',?4,?5)",params![block_relation_id,source.block_id,block,group,now]))?;
            origin_relations = Some((variant_relation_id, block_relation_id));
        }
    }
    require_one(tx.execute("UPDATE story_nodes SET revision=revision+1,updated_at=max(updated_at,?1) WHERE id=?2 AND revision=?3",params![now,request.node_id,request.expected_node_revision]))?;
    let variant = get(&tx, project, &request.work_id, &id)?;
    capture(&tx, &variant, command.transaction(), "initial", now)?;
    let origin = origins::seal(
        &tx,
        actor,
        request,
        source_point,
        &variant,
        command.transaction(),
        origin_relations
            .as_ref()
            .map(|(a, b)| (a.as_str(), b.as_str())),
    );
    command.commit_variant(
        tx,
        &id,
        now,
        Effect {
            result: json!({"variant_id":id,"origin":origin}),
            forward: json!({"created":variant,"origin":origin}),
            inverse: json!({"variant_id":id,"archived":true}),
            group,
        },
    )?;
    Ok(variant)
}
pub(crate) fn apply(
    tx: &Transaction<'_>,
    before: &Variant,
    text: &str,
    copy_on_write: bool,
    group: &str,
    now: i64,
) -> Result<Variant, String> {
    if before.reference && !copy_on_write {
        return Err("READ_ONLY".into());
    }
    if !before.reference && copy_on_write {
        return Err(INVALID.into());
    }
    if before.reference {
        let block = insert_block(tx, &before.id, text, now)?;
        require_one(tx.execute("UPDATE content_variant_items SET content_block_id=?1,inclusion_mode='owned',revision=revision+1,updated_at=max(updated_at,?2) WHERE variant_id=?3 AND content_block_id=?4 AND inclusion_mode='reference'",params![block,now,before.id,before.block_id]))?;
        require_one(tx.execute("INSERT INTO content_block_relations(id,source_block_id,target_block_id,relation_type,operation_group_id,created_at) VALUES(?1,?2,?3,'copy_on_write_from',?4,?5)",params![ids::new_id()?,before.block_id,block,group,now]))?;
    } else {
        require_one(tx.execute("UPDATE content_blocks SET content_json=?1,revision=revision+1,updated_at=max(updated_at,?2) WHERE id=?3 AND owner_variant_id=?4 AND revision=?5 AND deleted_at IS NULL",params![body(text),now,before.block_id,before.id,before.block_revision]))?;
    }
    require_one(tx.execute("UPDATE content_variants SET revision=revision+1,updated_at=max(updated_at,?1) WHERE id=?2 AND revision=?3 AND deleted_at IS NULL",params![now,before.id,before.revision]))?;
    get(tx, &before.project_id, &before.work_id, &before.id)
}
pub(crate) fn save(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Edit,
) -> Result<Variant, String> {
    if request.project_id != project
        || !(1..MAX).contains(&request.expected_revision)
        || !(1..MAX).contains(&request.expected_block_revision)
    {
        return Err(INVALID.into());
    }
    let kind = if request.restore_revision_id.is_some() {
        "variant.restore"
    } else {
        "variant.save"
    };
    let command = Command::new(project, actor, &request.command_id, kind, json!(request))?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let before = get(&tx, project, &request.work_id, &request.variant_id)?;
    if before.node_id != request.node_id {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    if let Some(reply) = command.replay(&tx)? {
        if reply["variant_id"].as_str() != Some(before.id.as_str())
            || reply["revision"].as_i64() != Some(request.expected_revision + 1)
        {
            return Err("HISTORY_INVALID".into());
        }
        if before.revision != request.expected_revision + 1 || before.text != request.text {
            return Err(CONFLICT.into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(before);
    }
    if before.revision != request.expected_revision
        || before.block_revision != request.expected_block_revision
    {
        return Err(CONFLICT.into());
    }
    if before.reference && !request.copy_on_write {
        return Err("READ_ONLY".into());
    }
    if !before.reference && request.copy_on_write {
        return Err(INVALID.into());
    }
    let now = ids::now_ms();
    let group = ids::new_id()?;
    if let Some(id) = &request.restore_revision_id {
        let versions = history(&tx, project, &request.work_id, &before.id)?;
        let old = versions
            .iter()
            .find(|v| &v.id == id)
            .ok_or("HISTORY_NOT_FOUND")?;
        if old.snapshot.text != request.text {
            return Err("HISTORY_INVALID".into());
        }
        capture(&tx, &before, command.transaction(), "pre_restore", now)?;
    }
    let after = apply(
        &tx,
        &before,
        &request.text,
        request.copy_on_write,
        &group,
        now,
    )?;
    crate::creative_recovery::retire(
        &tx,
        project,
        actor,
        &crate::creative_recovery::Current::Variant(before.clone()),
        now,
    )?;
    capture(
        &tx,
        &after,
        command.transaction(),
        if request.restore_revision_id.is_some() {
            "post_restore"
        } else {
            "manual"
        },
        now,
    )?;
    command.commit_variant(
        tx,
        &after.id,
        now,
        Effect {
            result: json!({"variant_id":after.id,"revision":after.revision}),
            forward: json!({"snapshot":after}),
            inverse: json!({"snapshot":before}),
            group,
        },
    )?;
    Ok(after)
}
pub(crate) fn primary(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Primary,
) -> Result<Variant, String> {
    if request.project_id != project {
        return Err(INVALID.into());
    }
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        "variant.primary",
        json!(request),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let before = get(&tx, project, &request.work_id, &request.variant_id)?;
    if let Some(reply) = command.replay(&tx)? {
        if reply["variant_id"].as_str() != Some(before.id.as_str())
            || reply["revision"].as_i64() != Some(before.revision)
            || !before.is_primary
        {
            return Err(CONFLICT.into());
        }
        if let Some(previous) = &request.previous_primary_id {
            let transaction:String=tx.query_row(
                "SELECT transaction_id FROM command_receipts WHERE project_id=?1 AND environment_id='development' AND command_id=?2",
                params![project,request.command_id],|r|r.get(0)).map_err(sql_error)?;
            primary_history::verify(&tx, project, &request.work_id, previous, &transaction, None)?;
        }
        tx.commit().map_err(sql_error)?;
        return Ok(before);
    }
    if before.node_id != request.node_id
        || before.revision != request.expected_revision
        || before.node_revision != request.expected_node_revision
        || before.is_primary
    {
        return Err(CONFLICT.into());
    }
    let previous:Option<String>=tx.query_row("SELECT id FROM content_variants WHERE node_id=?1 AND is_primary=1 AND deleted_at IS NULL",[&before.node_id],|r|r.get(0)).optional().map_err(sql_error)?;
    if previous != request.previous_primary_id {
        return Err(CONFLICT.into());
    }
    let previous = previous
        .map(|id| get(&tx, project, &request.work_id, &id))
        .transpose()?;
    if previous.as_ref().map(|p| p.revision) != request.expected_previous_revision {
        return Err(CONFLICT.into());
    }
    let now = ids::now_ms();
    if let Some(previous) = &previous {
        require_one(tx.execute("UPDATE content_variants SET is_primary=0,revision=revision+1,updated_at=max(updated_at,?1) WHERE id=?2 AND revision=?3",params![now,previous.id,previous.revision]))?;
        capture(
            &tx,
            &get(&tx, project, &request.work_id, &previous.id)?,
            command.transaction(),
            "manual",
            now,
        )?;
    }
    require_one(tx.execute("UPDATE content_variants SET is_primary=1,revision=revision+1,updated_at=max(updated_at,?1) WHERE id=?2 AND revision=?3",params![now,before.id,before.revision]))?;
    require_one(tx.execute("UPDATE story_nodes SET revision=revision+1,updated_at=max(updated_at,?1) WHERE id=?2 AND revision=?3",params![now,before.node_id,before.node_revision]))?;
    let after = get(&tx, project, &request.work_id, &before.id)?;
    capture(&tx, &after, command.transaction(), "manual", now)?;
    let mut result = json!({"variant_id":after.id,"revision":after.revision});
    if let Some(replaced) = &previous {
        result["demotion"] = primary_history::receipt(&tx, command.transaction(), replaced)?;
    }
    command.commit_variant(
        tx,
        &after.id,
        now,
        Effect {
            result,
            forward: json!({"primary":after}),
            inverse: json!({"primary":previous}),
            group: ids::new_id()?,
        },
    )?;
    Ok(after)
}
#[cfg(test)]
#[path = "variant_tests.rs"]
mod tests;
/// Read-only resolution for a superseded pending buffer. Never apply the old
/// request while the author is deciding to save different text.
pub(crate) fn check(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Edit,
) -> Result<Option<Variant>, String> {
    if request.project_id != project
        || !(1..MAX).contains(&request.expected_revision)
        || !(1..MAX).contains(&request.expected_block_revision)
    {
        return Err(INVALID.into());
    }
    let kind = if request.restore_revision_id.is_some() {
        "variant.restore"
    } else {
        "variant.save"
    };
    let command = Command::new(project, actor, &request.command_id, kind, json!(request))?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .map_err(sql_error)?;
    let current = get(&tx, project, &request.work_id, &request.variant_id)?;
    if current.node_id != request.node_id {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let reply = command.replay(&tx)?;
    let result = if let Some(reply) = reply {
        if reply["variant_id"].as_str() != Some(current.id.as_str())
            || reply["revision"].as_i64() != Some(request.expected_revision + 1)
        {
            return Err("HISTORY_INVALID".into());
        }
        if current.revision != request.expected_revision + 1 || current.text != request.text {
            return Err(CONFLICT.into());
        }
        Some(current)
    } else {
        if current.revision != request.expected_revision
            || current.block_revision != request.expected_block_revision
        {
            return Err(CONFLICT.into());
        }
        None
    };
    tx.commit().map_err(sql_error)?;
    Ok(result)
}

#[cfg(test)]
#[path = "variants_lineage_tests.rs"]
mod lineage_tests;

#[path = "variants_origins.rs"]
pub(crate) mod origins;

#[cfg(test)]
#[path = "variants_test_support.rs"]
mod test_support;
