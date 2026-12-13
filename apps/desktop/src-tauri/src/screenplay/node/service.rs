use super::*;

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Create {
    pub project_id: String,
    pub work_id: String,
    pub node_id: String,
    pub source_variant_id: String,
    pub expected_node_revision: i64,
    pub expected_source_revision: i64,
    pub expected_block_revision: i64,
    pub title: String,
    pub seed_from_text: bool,
    pub command_id: String,
}

pub(crate) fn create(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Create,
) -> Result<Snapshot, String> {
    if project != request.project_id
        || ![
            &request.work_id,
            &request.node_id,
            &request.source_variant_id,
        ]
        .iter()
        .all(|id| ids::valid_id(id))
    {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let title = ids::title(&request.title)?;
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        "screenplay.node_create",
        json!(request),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    if let Some(saved) = command.replay(&tx)? {
        let document = saved["documentId"].as_str().ok_or(LINKED)?;
        let owner = link(&tx, document)?;
        let current = get(&tx, project, document)?;
        if current.work_id != request.work_id
            || owner.node_id != request.node_id
            || owner.source_variant_id != request.source_variant_id
            || saved["variantId"] != owner.variant_id
        {
            return Err("HISTORY_INVALID".into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(current);
    }
    let source = crate::variants::get(&tx, project, &request.work_id, &request.source_variant_id)?;
    if source.node_id != request.node_id
        || source.node_revision != request.expected_node_revision
        || source.revision != request.expected_source_revision
        || source.block_revision != request.expected_block_revision
    {
        return Err("REVISION_CONFLICT".into());
    }
    let pending:bool=tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM save_checkpoints WHERE project_id=?1 AND environment_id='development'
          AND entity_type='content_variant' AND entity_id IN (?2,?3) AND status='available')",
        params![project,source.id,source.owner_variant_id],|r|r.get(0)).map_err(sql_error)?;
    if pending {
        return Err("RECOVERY_PENDING".into());
    }
    let now = ids::now_ms();
    let variant = ids::new_id()?;
    let document = ids::new_id()?;
    let group = ids::new_id()?;
    let relation = if request.seed_from_text {
        "derived_from"
    } else {
        "alternative_to"
    };
    let origin = Origin {
        source_variant_id: source.id.clone(),
        source_block_id: source.block_id.clone(),
        source_revision: source.revision,
        source_block_revision: source.block_revision,
        relation_type: relation.into(),
    };
    require_one(tx.execute(
        "INSERT INTO content_variants(id,node_id,name,variant_type,editor_type,settings_json,is_primary,created_at,updated_at)
         VALUES(?1,?2,?3,'screenplay','screenplay',?4,0,?5,?5)",params![variant,source.node_id,title,SETTINGS,now]))?;
    require_one(tx.execute(
        "INSERT INTO variant_relations(id,source_variant_id,target_variant_id,relation_type,created_at)
         VALUES(?1,?2,?3,?4,?5)",params![ids::new_id()?,source.id,variant,relation,now]))?;
    require_one(tx.execute(
        "INSERT INTO documents(id,work_id,title,document_type,format,editor_type,settings_json,created_at,updated_at)
         VALUES(?1,?2,?3,'screenplay','screenplay','screenplay',?4,?5,?5)",params![document,source.work_id,title,SETTINGS,now]))?;
    require_one(tx.execute(
        "INSERT INTO document_node_links(id,document_id,node_id,content_variant_id,display_order,include_node_title,
             inclusion_mode,metadata_json,created_at,updated_at)
         VALUES(?1,?2,?3,?4,0,0,'reference',?5,?6,?6)",
        params![ids::new_id()?,document,source.node_id,variant,json!(origin).to_string(),now]))?;
    require_one(tx.execute(
        "UPDATE story_nodes SET revision=revision+1,updated_at=max(updated_at,?1)
         WHERE id=?2 AND revision=?3 AND deleted_at IS NULL AND revision<?4",
        params![now, source.node_id, source.node_revision, MAX],
    ))?;
    let owner = link(&tx, &document)?;
    // Exact text, including CRLF and empty paragraphs, is a single editable
    // action element. No generated scene headings or dialogue are implied.
    let line = Line {
        key: ids::new_id()?,
        kind: "action".into(),
        text: if request.seed_from_text {
            source.text
        } else {
            String::new()
        },
        scene: None,
        speech: None,
        source_keys: None,
        read_only: None,
    };
    let block = insert(&tx, &owner, &line, 0, now)?;
    if request.seed_from_text {
        require_one(tx.execute("INSERT INTO content_block_relations(id,source_block_id,target_block_id,relation_type,operation_group_id,created_at)
        VALUES(?1,?2,?3,'transformed_from',?4,?5)",params![ids::new_id()?,source.block_id,block,group,now]))?;
    }
    let after = get(&tx, project, &document)?;
    super::super::capture(&tx, &after, command.transaction(), now, "initial")?;
    command.commit(
        tx,
        &after.work(),
        now,
        Effect {
            result: json!({"documentId":document,"variantId":variant}),
            forward: json!({"created":after,"nodeLink":owner}),
            inverse: json!({"documentId":document,"variantId":variant,"archived":true}),
            group,
        },
    )?;
    Ok(after)
}

pub(in crate::screenplay) fn insert(
    tx: &Transaction<'_>,
    owner: &Link,
    line: &Line,
    index: usize,
    now: i64,
) -> Result<String, String> {
    let block = ids::new_id()?;
    let item = ids::new_id()?;
    let typ = block_type(&line.kind);
    tx.execute(
        "INSERT INTO content_block_types(type_key,display_name,created_at,updated_at)
          VALUES(?1,?2,?3,?3) ON CONFLICT(type_key) DO NOTHING",
        params![typ, line.kind, now],
    )
    .map_err(sql_error)?;
    require_one(tx.execute("INSERT INTO content_blocks(id,origin_variant_id,owner_variant_id,block_type,content_json,metadata_json,created_at,updated_at)
        VALUES(?1,?2,?2,?3,?4,?5,?6,?6)",params![block,owner.variant_id,typ,serde_json::to_string(line).map_err(|_|INVALID)?,SETTINGS,now]))?;
    require_one(tx.execute("INSERT INTO content_variant_items(id,variant_id,content_block_id,sort_order,inclusion_mode,created_at,updated_at)
        VALUES(?1,?2,?3,?4,'owned',?5,?5)",params![item,owner.variant_id,block,index as i64,now]))?;
    require_one(tx.execute("INSERT INTO document_items(id,document_id,item_type,variant_id,content_variant_item_id,document_node_link_id,sort_order,created_at,updated_at)
        VALUES(?1,?2,'variant_content',?3,?4,?5,?6,?7,?7)",params![ids::new_id()?,owner.document_id,owner.variant_id,item,owner.link_id,index as i64,now]))?;
    Ok(block)
}

pub(in crate::screenplay) fn prepare(
    tx: &Transaction<'_>,
    owner: &Link,
    now: i64,
) -> Result<(), String> {
    // Previous placements remain in the sealed aggregate. Blocks, origins
    // and edges are append-only. A second owner or external FK blocks a rewrite.
    tx.execute(
        "DELETE FROM content_variant_items WHERE variant_id=?1",
        [&owner.variant_id],
    )
    .map_err(sql_error)?;
    require_one(tx.execute(
        "UPDATE content_variants SET revision=revision+1,updated_at=max(updated_at,?1)
        WHERE id=?2 AND node_id=?3 AND revision<?4 AND deleted_at IS NULL",
        params![now, owner.variant_id, owner.node_id, MAX],
    ))
}

pub(in crate::screenplay) fn sources(
    db: &Connection,
    owner: &Link,
) -> Result<HashMap<String, String>, String> {
    let mut q=db.prepare_cached(
        "SELECT b.id,b.content_json,b.block_type,(b.origin_variant_id=?1 AND b.owner_document_id IS NULL
          AND b.origin_document_id IS NULL AND b.metadata_json=?2 AND b.revision=1 AND b.deleted_at IS NULL
          AND t.category='text' AND t.schema_version=1 AND t.is_container=0 AND t.schema_json IS NULL
          AND NOT EXISTS(SELECT 1 FROM content_variant_items c WHERE c.content_block_id=b.id
             AND (c.variant_id<>?1 OR c.inclusion_mode<>'owned'))) IS TRUE
         FROM content_blocks b LEFT JOIN content_block_types t ON t.type_key=b.block_type
         WHERE b.owner_variant_id=?1 ORDER BY b.rowid").map_err(sql_error)?;
    let mut rows = q
        .query(params![owner.variant_id, SETTINGS])
        .map_err(sql_error)?;
    let mut sources = HashMap::new();
    while let Some(row) = rows.next().map_err(sql_error)? {
        let id: String = row.get(0).map_err(sql_error)?;
        let raw: String = row.get(1).map_err(sql_error)?;
        let line: Line = serde_json::from_str(&raw).map_err(|_| LINKED)?;
        if !ids::valid_id(&id)
            || !row.get::<_, bool>(3).map_err(sql_error)?
            || row.get::<_, String>(2).map_err(sql_error)? != block_type(&line.kind)
        {
            return Err(LINKED.into());
        }
        validate(std::slice::from_ref(&line))?;
        sources.insert(line.key, id);
    }
    Ok(sources)
}
