use super::*;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Stored {
    pub id: String,
    pub version: i64,
    pub kind: String,
    pub status: String,
    pub body: String,
    pub author: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub anchor_id: String,
    pub anchor_revision: i64,
    pub chapter_id: String,
    pub block_id: String,
    pub anchor_status: String,
    pub anchor: Anchor,
}
impl Stored {
    pub(super) fn validate_archive(&self) -> Result<(), String> {
        if !ids::valid_id(&self.id)
            || !ids::valid_id(&self.anchor_id)
            || !ids::valid_id(&self.author)
            || !ids::valid_id(&self.chapter_id)
            || !ids::valid_id(&self.block_id)
            || !kind(&self.kind)
            || !status(&self.status)
            || self.version < 1
            || self.anchor_revision < 1
            || self.version > serde_jcs::MAX_SAFE_INTEGER as i64
            || self.anchor_revision > serde_jcs::MAX_SAFE_INTEGER as i64
            || self.created_at < 0
            || self.updated_at < self.created_at
            || !matches!(self.anchor_status.as_str(), "attached" | "orphaned")
        {
            return Err(INVALID.into());
        }
        body(&self.kind, &self.body)?;
        self.anchor.validate()?;
        Ok(())
    }
    pub fn present(&self, work: &Work, actor: &str) -> Result<Annotation, String> {
        self.validate_archive()?;
        let chapter = work
            .chapters
            .iter()
            .find(|c| c.id == self.chapter_id)
            .ok_or(INVALID)?;
        let attached = self.anchor_status == "attached";
        if attached {
            self.anchor.verify(&self.block_id, chapter)?;
        }
        Ok(Annotation {
            id: self.id.clone(),
            version: self.version,
            kind: self.kind.clone(),
            status: self.status.clone(),
            body: self.body.clone(),
            updated_at: self.updated_at,
            chapter_id: self.chapter_id.clone(),
            quote: self.anchor.quote.clone(),
            start: attached.then_some(self.anchor.start),
            archived: chapter.archived,
            read_only: chapter.archived || self.author != actor,
        })
    }
}
pub(super) fn load(db: &Connection, project: &str, document: &str) -> Result<Vec<Stored>, String> {
    let count:i64=db.query_row("SELECT count(*) FROM comments WHERE project_id=?1 AND target_entity_type='document' AND target_entity_id=?2",params![project,document],|r|r.get(0)).map_err(sql_error)?;
    if count < 0 || count as usize > LIMIT {
        return Err("批注数量过多，无法完整读取。".into());
    }
    let mut q=db.prepare_cached("SELECT c.id,c.revision,c.comment_type,c.status,c.body,c.author_id,c.created_at,c.updated_at,
       a.id,a.revision,a.document_item_id,a.content_block_id,a.status,a.anchor_data_json,a.fingerprint_sha256,a.context_snapshot
       FROM comments c JOIN content_anchors a ON a.comment_id=c.id AND a.document_id=c.target_entity_id
       WHERE c.project_id=?1 AND c.target_entity_type='document' AND c.target_entity_id=?2
       ORDER BY c.updated_at DESC,c.id").map_err(sql_error)?;
    let rows = q
        .query_map(params![project, document], |r| {
            Ok((
                Stored {
                    id: r.get(0)?,
                    version: r.get(1)?,
                    kind: r.get(2)?,
                    status: r.get(3)?,
                    body: r.get(4)?,
                    author: r.get(5)?,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                    anchor_id: r.get(8)?,
                    anchor_revision: r.get(9)?,
                    chapter_id: r.get(10)?,
                    block_id: r.get(11)?,
                    anchor_status: r.get(12)?,
                    anchor: Anchor::empty(),
                },
                r.get::<_, String>(13)?,
                r.get::<_, String>(14)?,
                r.get::<_, String>(15)?,
            ))
        })
        .map_err(sql_error)?;
    let mut result = Vec::new();
    for row in rows {
        let (mut item, data, fingerprint, context) = row.map_err(sql_error)?;
        item.anchor = serde_json::from_str(&data).map_err(|_| INVALID)?;
        if item.anchor.fingerprint(&item.chapter_id, &item.block_id)? != fingerprint
            || item.anchor.context() != context
        {
            return Err(INVALID.into());
        }
        result.push(item);
    }
    if result.len() != count as usize {
        return Err(INVALID.into());
    }
    Ok(result)
}
pub(super) fn put(
    tx: &Transaction<'_>,
    project: &str,
    document: &str,
    before: Option<&Stored>,
    after: &Stored,
) -> Result<(), String> {
    let changed = if let Some(old) = before {
        tx.execute("UPDATE comments SET body=?1,status=?2,updated_at=?3,revision=?4 WHERE id=?5 AND project_id=?6 AND target_entity_id=?7 AND revision=?8",
          params![after.body,after.status,after.updated_at,after.version,after.id,project,document,old.version]).map_err(sql_error)?
    } else {
        tx.execute("INSERT INTO comments(id,project_id,target_entity_type,target_entity_id,comment_type,body,status,source,author_id,created_at,updated_at,revision)
          VALUES(?1,?2,'document',?3,?4,?5,?6,'user',?7,?8,?9,?10)",params![after.id,project,document,after.kind,after.body,after.status,after.author,after.created_at,after.updated_at,after.version]).map_err(sql_error)?
    };
    if changed != 1 {
        return Err(CONFLICT.into());
    }
    if before.is_some_and(|old| old.anchor_revision == after.anchor_revision) {
        return Ok(());
    }
    let data = serde_json::to_string(&after.anchor).map_err(|_| INVALID)?;
    let fingerprint = after
        .anchor
        .fingerprint(&after.chapter_id, &after.block_id)?;
    let context = after.anchor.context();
    let changed = if let Some(old) = before {
        tx.execute("UPDATE content_anchors SET document_item_id=?1,content_block_id=?2,anchor_data_json=?3,fingerprint_sha256=?4,status=?5,context_snapshot=?6,updated_at=?7,revision=?8
          WHERE id=?9 AND comment_id=?10 AND document_id=?11 AND revision=?12",params![after.chapter_id,after.block_id,data,fingerprint,after.anchor_status,context,after.updated_at,after.anchor_revision,after.anchor_id,after.id,document,old.anchor_revision]).map_err(sql_error)?
    } else {
        tx.execute("INSERT INTO content_anchors(id,comment_id,document_id,document_item_id,content_block_id,anchor_type,anchor_data_json,fingerprint_sha256,status,context_snapshot,created_at,updated_at,revision)
          VALUES(?1,?2,?3,?4,?5,'text_range',?6,?7,?8,?9,?10,?11,?12)",params![after.anchor_id,after.id,document,after.chapter_id,after.block_id,data,fingerprint,after.anchor_status,context,after.created_at,after.updated_at,after.anchor_revision]).map_err(sql_error)?
    };
    if changed != 1 {
        return Err(CONFLICT.into());
    }
    Ok(())
}
