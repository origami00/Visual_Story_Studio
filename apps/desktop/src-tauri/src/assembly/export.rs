use super::*;
use crate::{
    export::Request as ExportRequest,
    manuscripts::{Chapter, Work},
};

/// Resolve IDs on the same read snapshot used to verify every source. Never
/// accept a title, text, order override for an unknown item, or a raw path.
pub(crate) fn project(
    db: &Connection,
    project: &str,
    request: &ExportRequest,
) -> Result<Work, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    if request.project_id != project || request.chapter_ids.is_empty() {
        return Err(INVALID.into());
    }
    let catalog = load(&tx, project, &request.work_id)?;
    if request.assembly_source_hash.as_ref() != Some(&catalog.source_hash) {
        return Err(CHANGED.into());
    }
    let doc = catalog
        .documents
        .iter()
        .find(|d| d.document_id == request.document_id && d.revision == request.revision)
        .ok_or(CHANGED)?;
    let mut indices: HashMap<_, _> = doc
        .placements
        .iter()
        .map(|p| (p.body_item_id.as_str(), p))
        .collect();
    let by_id = source_index(&catalog.sources);
    let mut chapters = Vec::new();
    let mut bytes = 0usize;
    {
        let mut pending=tx.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM save_checkpoints WHERE project_id=?1 AND environment_id='development'
               AND entity_type='content_variant' AND status='available' AND entity_id IN (?2,?3))").map_err(sql_error)?;
        for item in &request.chapter_ids {
            let p = indices.remove(item.as_str()).ok_or(INVALID)?;
            let src = by_id.get(p.variant_id.as_str()).ok_or(CHANGED)?;
            if pending
                .query_row(
                    params![project, p.variant_id, src.variant.owner_variant_id],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(sql_error)?
            {
                return Err("所选正文版本或其引用来源有未处理的草稿，请先处理草稿再导出。".into());
            }
            // A short arrangement can repeat a very large source many times.
            bytes = bytes
                .checked_add(src.variant.text.len())
                .filter(|b| *b <= 256 * 1024 * 1024)
                .ok_or("组稿正文超过单次导出容量，请分段选择后导出。")?;
            chapters.push(Chapter {
                id: p.body_item_id.clone(),
                title: if p.title_item_id.is_some() {
                    src.node_title.clone()
                } else {
                    String::new()
                },
                text: src.variant.text.clone(),
                archived: false,
                section_id: None,
                updated_at: 0,
                block_id: src.variant.block_id.clone(),
                block_revision: src.variant.block_revision,
            });
        }
    }
    let work = Work {
        id: doc.work_id.clone(),
        document_id: doc.document_id.clone(),
        title: doc.title.clone(),
        chapters,
        sectioned: true,
        revision: doc.revision,
        updated_at: 0,
    };
    tx.commit().map_err(sql_error)?;
    Ok(work)
}
