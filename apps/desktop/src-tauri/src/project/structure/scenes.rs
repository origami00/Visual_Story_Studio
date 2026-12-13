//! Scene fields live on their D02 node. Clue notes have stable identities;
//! resolved notes share a typed, same-Work relationship without owning prose.
use super::*;

const SCHEMA: &str = "vss.scene.v1";
const RELATION_SCHEMA: &str = "vss.scene_relation.v1";
const RELATION: &str = "foreshadows";

fn view_project(db: &Connection, work: &Work) -> Result<String, String> {
    db.query_row(
        "SELECT project_id FROM works WHERE id=?1",
        [&work.id],
        |r| r.get(0),
    )
    .map_err(sql)
}

pub(super) fn draft_status() -> String {
    "draft".into()
}
pub(super) fn is_draft(status: &str) -> bool {
    status == "draft"
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Clue {
    id: String,
    text: String,
    target_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Details {
    schema: String,
    goal: String,
    conflict: String,
    outcome: String,
    time: String,
    place: String,
    progress: u8,
    pub(super) clues: Vec<Clue>,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}
impl Default for Details {
    fn default() -> Self {
        Self {
            schema: SCHEMA.into(),
            goal: String::new(),
            conflict: String::new(),
            outcome: String::new(),
            time: String::new(),
            place: String::new(),
            progress: 0,
            clues: vec![],
            extensions: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Relation {
    id: String,
    source_id: String,
    target_id: String,
    relation_type: String,
    description: String,
    pub(super) metadata: Value,
    revision: i64,
    created_at: i64,
    updated_at: i64,
    pub(super) deleted_at: Option<i64>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RelationMetadata {
    schema: String,
    clue_ids: Vec<String>,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Fields {
    title: String,
    summary: String,
    status: String,
    goal: String,
    conflict: String,
    outcome: String,
    time: String,
    place: String,
    progress: u8,
    character_ids: Vec<String>,
    event_ids: Vec<String>,
    document_ids: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Change {
    Edit {
        node_id: String,
        revision: i64,
        fields: Box<Fields>,
    },
    AddClue {
        node_id: String,
        revision: i64,
        text: String,
    },
    ResolveClue {
        node_id: String,
        revision: i64,
        clue_id: String,
        target_id: String,
        target_revision: i64,
    },
    ReopenClue {
        node_id: String,
        revision: i64,
        clue_id: String,
        target_id: String,
        target_revision: i64,
    },
}
impl Change {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Edit { .. } => "编辑场景",
            Self::AddClue { .. } => "记录伏笔",
            Self::ResolveClue { .. } => "回收伏笔",
            Self::ReopenClue { .. } => "重开伏笔",
        }
    }
    fn node(&self) -> (&str, i64) {
        match self {
            Self::Edit {
                node_id, revision, ..
            }
            | Self::AddClue {
                node_id, revision, ..
            }
            | Self::ResolveClue {
                node_id, revision, ..
            }
            | Self::ReopenClue {
                node_id, revision, ..
            } => (node_id, *revision),
        }
    }
}

pub(super) fn available(db: &Connection) -> Result<bool, String> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='story_node_relations')",[],|r|r.get(0)).map_err(sql)
}

pub(super) fn relations(db: &Connection, work: &str) -> Result<Vec<Relation>, String> {
    let mut query=db.prepare("SELECT id,source_node_id,target_node_id,relation_type,description,metadata_json,
        revision,created_at,updated_at,deleted_at FROM story_node_relations WHERE work_id=?1 ORDER BY id").map_err(sql)?;
    let mut rows = query.query([work]).map_err(sql)?;
    let mut result = vec![];
    while let Some(row) = rows.next().map_err(sql)? {
        let metadata: String = row.get(5).map_err(sql)?;
        let metadata: Value = serde_json::from_str(&metadata).map_err(|_| INVALID)?;
        if !metadata.is_object() {
            return Err(INVALID.into());
        }
        result.push(Relation {
            id: row.get(0).map_err(sql)?,
            source_id: row.get(1).map_err(sql)?,
            target_id: row.get(2).map_err(sql)?,
            relation_type: row.get(3).map_err(sql)?,
            description: row.get(4).map_err(sql)?,
            metadata,
            revision: row.get(6).map_err(sql)?,
            created_at: row.get(7).map_err(sql)?,
            updated_at: row.get(8).map_err(sql)?,
            deleted_at: row.get(9).map_err(sql)?,
        });
    }
    Ok(result)
}

fn text(value: &str) -> Result<(), String> {
    if value.contains('\0') {
        Err("场景内容不能含有空字符。".into())
    } else {
        Ok(())
    }
}
fn note(value: &str) -> Result<(), String> {
    text(value)?;
    if value.trim().is_empty() {
        Err("请输入伏笔内容。".into())
    } else {
        Ok(())
    }
}
fn relation_metadata(relation: &Relation) -> Result<RelationMetadata, String> {
    let meta: RelationMetadata =
        serde_json::from_value(relation.metadata.clone()).map_err(|_| INVALID)?;
    if meta.schema != RELATION_SCHEMA
        || meta.clue_ids.iter().any(|id| !ids::valid_id(id))
        || meta.clue_ids.iter().collect::<HashSet<_>>().len() != meta.clue_ids.len()
    {
        return Err(INVALID.into());
    }
    Ok(meta)
}

pub(super) fn validate(view: &StructureView) -> Result<(), String> {
    let nodes: HashMap<_, _> = view.nodes.iter().map(|n| (&n.id, n)).collect();
    let mut all_clues = HashSet::new();
    for node in &view.nodes {
        if tree::name(&node.status)? != node.status {
            return Err(INVALID.into());
        }
        if node
            .metadata_extensions
            .keys()
            .any(|key| ["schema", "attributes", "archiveRootId", "scene"].contains(&key.as_str()))
        {
            return Err(INVALID.into());
        }
        let Some(scene) = &node.scene else { continue };
        if !view.scene_available || scene.schema != SCHEMA || scene.progress > 100 {
            return Err(INVALID.into());
        }
        for value in [
            &scene.goal,
            &scene.conflict,
            &scene.outcome,
            &scene.time,
            &scene.place,
        ] {
            text(value)?
        }
        for clue in &scene.clues {
            note(&clue.text)?;
            if !ids::valid_id(&clue.id) || !all_clues.insert(&clue.id) {
                return Err(INVALID.into());
            }
            if let Some(target) = &clue.target_id {
                let target = nodes.get(target).ok_or(INVALID)?;
                if target.id == node.id || target.level_id != node.level_id {
                    return Err(INVALID.into());
                }
                let matching: Vec<_> = view
                    .relations
                    .iter()
                    .filter(|r| {
                        r.deleted_at.is_none()
                            && r.source_id == node.id
                            && r.target_id == target.id
                            && r.relation_type == RELATION
                    })
                    .collect();
                if matching.len() != 1
                    || !relation_metadata(matching[0])?.clue_ids.contains(&clue.id)
                {
                    return Err(INVALID.into());
                }
            }
        }
    }
    let mut ids_seen = HashSet::new();
    let mut pairs = HashSet::new();
    for relation in &view.relations {
        if !view.scene_available
            || !ids::valid_id(&relation.id)
            || !ids_seen.insert(&relation.id)
            || !nodes.contains_key(&relation.source_id)
            || !nodes.contains_key(&relation.target_id)
            || relation.source_id == relation.target_id
            || !(1..=MAX).contains(&relation.revision)
            || relation.created_at < 0
            || relation.updated_at < relation.created_at
            || relation.deleted_at.is_some_and(|n| n < relation.created_at)
            || tree::name(&relation.relation_type)? != relation.relation_type
        {
            return Err(INVALID.into());
        }
        if relation.deleted_at.is_none()
            && !pairs.insert((
                &relation.source_id,
                &relation.target_id,
                &relation.relation_type,
            ))
        {
            return Err(INVALID.into());
        }
        if relation.relation_type == RELATION {
            let meta = relation_metadata(relation)?;
            if relation.deleted_at.is_none() {
                let source = nodes.get(&relation.source_id).ok_or(INVALID)?;
                let clues = &source.scene.as_ref().ok_or(INVALID)?.clues;
                if meta.clue_ids.is_empty()
                    || meta.clue_ids.iter().any(|id| {
                        !clues.iter().any(|clue| {
                            &clue.id == id && clue.target_id.as_ref() == Some(&relation.target_id)
                        })
                    })
                {
                    return Err(INVALID.into());
                }
            } else if !meta.clue_ids.is_empty() {
                return Err(INVALID.into());
            }
        }
    }
    Ok(())
}

pub(super) fn apply(
    tx: &Transaction<'_>,
    work: &Work,
    view: &StructureView,
    level: &str,
    change: &Change,
    now: i64,
) -> Result<String, String> {
    if !view.scene_available {
        return Err("请先升级故事关系数据格式，再编辑场景。".into());
    }
    if !view.template()?.levels.iter().any(|l| l.id == level) {
        return Err(TARGET.into());
    }
    let (id, revision) = change.node();
    let original = view
        .nodes
        .iter()
        .find(|n| n.id == id && !n.archived && n.level_id == level)
        .ok_or(TARGET)?;
    if original.revision != revision || revision >= MAX {
        return Err(CONFLICT.into());
    }
    let mut node = original.clone();
    let mut scene = node.scene.clone().unwrap_or_default();
    match change {
        Change::Edit { fields, .. } => {
            if fields.progress > 100
                || !["draft", "planned", "revised", "complete"].contains(&fields.status.as_str())
            {
                return Err(INVALID.into());
            }
            for value in [
                &fields.summary,
                &fields.goal,
                &fields.conflict,
                &fields.outcome,
                &fields.time,
                &fields.place,
            ] {
                text(value)?
            }
            let (characters, events) = crate::presentations::node_reference_ids(
                tx,
                &view_project(tx, work)?,
                &work.document_id,
                &work.id,
                id,
            )?;
            let same = |ids: &[String], actual: &HashSet<String>| {
                ids.len() == actual.len()
                    && ids.iter().collect::<HashSet<_>>().len() == ids.len()
                    && ids.iter().all(|id| actual.contains(id))
            };
            if !same(&fields.character_ids, &characters) || !same(&fields.event_ids, &events) {
                return Err(
                    "人物或事件呈现已变化，请重新读取。新增、终止关联须使用正式关联面板。".into(),
                );
            }
            let documents: HashSet<_> = view
                .links
                .iter()
                .filter(|l| l.node_id == id)
                .map(|l| &l.document_id)
                .collect();
            if fields.document_ids.iter().collect::<HashSet<_>>() != documents
                || fields.document_ids.len() != documents.len()
            {
                return Err("请从骨架的关联正文入口添加或解除章节关联。".into());
            }
            node.data.title = tree::name(&fields.title)?;
            node.data.summary = fields.summary.clone();
            node.status = fields.status.clone();
            scene.goal = fields.goal.clone();
            scene.conflict = fields.conflict.clone();
            scene.outcome = fields.outcome.clone();
            scene.time = fields.time.clone();
            scene.place = fields.place.clone();
            scene.progress = fields.progress;
        }
        Change::AddClue { text, .. } => {
            note(text)?;
            scene.clues.push(Clue {
                id: ids::new_id()?,
                text: text.clone(),
                target_id: None,
            });
        }
        Change::ResolveClue {
            clue_id,
            target_id,
            target_revision,
            ..
        }
        | Change::ReopenClue {
            clue_id,
            target_id,
            target_revision,
            ..
        } => {
            let reopen = matches!(change, Change::ReopenClue { .. });
            let target = view
                .nodes
                .iter()
                .find(|n| {
                    &n.id == target_id
                        && n.id != id
                        && n.level_id == level
                        && (reopen || !n.archived)
                })
                .ok_or(TARGET)?;
            if target.revision != *target_revision {
                return Err(CONFLICT.into());
            }
            let clue = scene
                .clues
                .iter_mut()
                .find(|c| &c.id == clue_id)
                .ok_or(TARGET)?;
            if (reopen && clue.target_id.as_ref() != Some(target_id))
                || (!reopen && clue.target_id.is_some())
            {
                return Err(CONFLICT.into());
            }
            let existing = view.relations.iter().find(|r| {
                r.source_id == id
                    && &r.target_id == target_id
                    && r.relation_type == RELATION
                    && r.deleted_at.is_none()
            });
            if let Some(relation) = existing {
                if relation.revision >= MAX {
                    return Err(CONFLICT.into());
                }
                let mut meta = relation_metadata(relation)?;
                if reopen {
                    let at = meta
                        .clue_ids
                        .iter()
                        .position(|c| c == clue_id)
                        .ok_or(INVALID)?;
                    meta.clue_ids.remove(at);
                } else {
                    if meta.clue_ids.contains(clue_id) {
                        return Err(INVALID.into());
                    }
                    meta.clue_ids.push(clue_id.clone());
                    meta.clue_ids.sort();
                }
                one(tx.execute("UPDATE story_node_relations SET metadata_json=?1,revision=revision+1,updated_at=?2,deleted_at=?3
                    WHERE id=?4 AND work_id=?5 AND revision=?6 AND deleted_at IS NULL",
                    params![serde_json::to_string(&meta).map_err(|_|INVALID)?,now,(reopen && meta.clue_ids.is_empty()).then_some(now),relation.id,work.id,relation.revision]))?;
            } else {
                if reopen {
                    return Err(INVALID.into());
                }
                let metadata = json!({"schema":RELATION_SCHEMA,"clueIds":[clue_id]});
                one(tx.execute("INSERT INTO story_node_relations(id,work_id,source_node_id,target_node_id,relation_type,
                    description,metadata_json,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,'',?6,?7,?7)",
                    params![ids::new_id()?,work.id,id,target_id,RELATION,metadata.to_string(),now]))?;
            }
            clue.target_id = (!reopen).then(|| target_id.clone());
        }
    }
    node.scene = Some(scene);
    if node == *original {
        return Err("场景内容没有变化。".into());
    }
    one(tx.execute("UPDATE story_nodes SET title=?1,summary=?2,status=?3,metadata_json=?4,revision=revision+1,updated_at=?5
        WHERE id=?6 AND work_id=?7 AND template_id=?8 AND level_id=?9 AND revision=?10 AND deleted_at IS NULL",
        params![node.data.title,node.data.summary,node.status,store::metadata(&node)?,now,id,work.id,view.template_id,level,revision]))?;
    Ok(id.into())
}
