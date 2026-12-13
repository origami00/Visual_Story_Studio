use super::*;
use rusqlite::{OptionalExtension, Params, Row};

// Older 005 data may use a semantic label such as "reference" in asset_type.
// The library's display grouping follows MIME; preview also checks the bytes.
const KIND: &str = "CASE WHEN f.mime_type IN ('image/png','image/jpeg','image/gif','image/webp') THEN 'image'
    WHEN f.mime_type LIKE 'video/%' THEN 'video' WHEN f.mime_type LIKE 'audio/%' THEN 'audio' ELSE 'attachment' END";

pub(crate) mod typed;
const REF_JSON: &str = "json_object('id',id,'assetId',asset_id,'targetType',target_type,'targetId',target_id,'usageRole',usage_role,
  'versionId',version_id,'targetRevision',target_revision,'targetTitle',linked_title,'currentRevision',current_revision)";

pub(super) fn check_document(db: &Connection, project: &str, document: &str) -> Result<(), String> {
    require(
        exists(
            db,
            "SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
        JOIN projects p ON p.id=w.project_id WHERE p.id=?1 AND d.id=?2 AND p.deleted_at IS NULL
        AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived')",
            params![project, document],
        )?,
        SCOPE,
    )
}

pub(super) fn revision(db: &Connection, project: &str) -> Result<i64, String> {
    db.query_row(
        "SELECT asset_library_revision FROM projects WHERE id=?1 AND deleted_at IS NULL",
        [project],
        |r| r.get(0),
    )
    .optional()
    .map_err(save::sql_error)?
    .ok_or_else(|| SCOPE.into())
}

fn exists(db: &Connection, sql: &str, parameters: impl Params) -> Result<bool, String> {
    db.query_row(sql, parameters, |r| r.get(0))
        .map_err(save::sql_error)
}

fn write(db: &Connection, sql: &str, parameters: impl Params) -> Result<(), String> {
    require(
        db.execute(sql, parameters).map_err(save::sql_error)? == 1,
        SCOPE,
    )
}

fn rows(db: &Connection, sql: &str, project: &str) -> Result<Vec<Value>, String> {
    let mut statement = db.prepare_cached(sql).map_err(save::sql_error)?;
    let mut records = statement.query([project]).map_err(save::sql_error)?;
    let mut list = Vec::new();
    while let Some(row) = records.next().map_err(save::sql_error)? {
        require(list.len() < 10_000, "本机素材库条目过多，无法完整读取。")?;
        let raw: String = row.get(0).map_err(save::sql_error)?;
        list.push(serde_json::from_str(&raw).map_err(|_| "HISTORY_INVALID")?);
    }
    Ok(list)
}

pub(super) fn graph(db: &Connection, project: &str) -> Result<Graph, String> {
    let refs = typed::unions(db)?;
    Ok(Graph{
        revision:revision(db,project)?,
        assets:rows(db,&format!("SELECT json_object('id',i.asset_id,'title',i.title,'fileName',f.file_name,'description',i.description,
            'assetType',{KIND},'mimeType',f.mime_type,'fileSize',f.file_size,'availability',f.availability_status,
            'sha256',f.hash,'version',v.version_no,'createdAt',i.created_at)
            FROM asset_library_items i JOIN asset_library_versions v ON v.asset_id=i.asset_id AND v.project_id=i.project_id
            JOIN assets f ON f.id=v.file_asset_id AND f.project_id=i.project_id
            WHERE i.project_id=?1 AND f.deleted_at IS NULL
            AND v.version_no=(SELECT max(last.version_no) FROM asset_library_versions last WHERE last.asset_id=i.asset_id)
            ORDER BY i.created_at DESC,i.asset_id"),project)?,
        versions:rows(db,"SELECT json_object('id',v.id,'assetId',v.asset_id,'version',v.version_no,'sourceName',v.source_name,
            'mimeType',f.mime_type,'fileSize',f.file_size,'sha256',f.hash,'availability',f.availability_status,
            'width',v.width,'height',v.height,'current',json(CASE WHEN NOT EXISTS(SELECT 1 FROM asset_library_versions later
             WHERE later.asset_id=v.asset_id AND later.version_no>v.version_no) THEN 'true' ELSE 'false' END),'createdAt',v.created_at)
            FROM asset_library_versions v JOIN assets f ON f.id=v.file_asset_id AND f.project_id=v.project_id
            WHERE v.project_id=?1 AND f.deleted_at IS NULL ORDER BY v.asset_id,v.version_no DESC",project)?,
        references:rows(db,&format!("SELECT {REF_JSON} FROM ({refs}) WHERE project_id=?1 AND deleted_at IS NULL
            ORDER BY asset_id,target_type,target_id,id"),project)?,
        targets:rows(db,"SELECT json_object('id',id,'title',title,'targetType',target_type) FROM (
            SELECT d.id,d.title,'document' AS target_type FROM documents d JOIN works w ON w.id=d.work_id
            WHERE w.project_id=?1 AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived'
            UNION ALL SELECT w.id,w.name,'work' FROM works w
            WHERE w.project_id=?1 AND w.deleted_at IS NULL AND w.archived_at IS NULL
            ) ORDER BY target_type,title,id",project)?,
        selected_asset_id:None,
        selected_version_id:None,
    })
}

fn physical(row: &Row<'_>) -> rusqlite::Result<Physical> {
    Ok(Physical {
        id: row.get(0)?,
        relative: row.get(1)?,
        kind: row.get(2)?,
        mime: row.get(3)?,
        size: row.get(4)?,
        sha256: row.get(5)?,
    })
}

pub(super) fn resolve(
    db: &Connection,
    project: &str,
    asset: &str,
    version: Option<&str>,
) -> Result<(String, Physical), String> {
    require(
        ids::valid_id(asset) && version.is_none_or(ids::valid_id),
        INVALID,
    )?;
    db.query_row(
        &format!(
            "SELECT f.id,f.relative_path,{KIND},f.mime_type,f.file_size,f.hash,v.id FROM asset_library_versions v
        JOIN assets f ON f.id=v.file_asset_id AND f.project_id=v.project_id
        WHERE v.project_id=?1 AND v.asset_id=?2 AND (?3 IS NULL OR v.id=?3) AND f.deleted_at IS NULL
        ORDER BY v.version_no DESC LIMIT 1"
        ),
        params![project, asset, version],
        |r| Ok((r.get(6)?, physical(r)?)),
    )
    .optional()
    .map_err(save::sql_error)?
    .ok_or_else(|| SCOPE.into())
}

type Existing = (Physical, String, String);

fn existing(db: &Connection, project: &str, input: &Input) -> Result<Vec<Existing>, String> {
    let mut stmt=db.prepare_cached(&format!("SELECT f.id,f.relative_path,{KIND},f.mime_type,f.file_size,f.hash,v.asset_id,v.id FROM assets f
        JOIN asset_library_versions v ON f.id=v.file_asset_id AND v.project_id=f.project_id
        WHERE f.project_id=?1 AND f.hash=?2 AND f.file_size=?3 AND f.mime_type=?4 AND f.deleted_at IS NULL
        AND NOT EXISTS(SELECT 1 FROM asset_library_versions sibling WHERE sibling.file_asset_id=f.id AND sibling.asset_id<v.asset_id)
        ORDER BY f.created_at,f.id")).map_err(save::sql_error)?;
    stmt.query_map(
        params![project, input.sha256, input.size as i64, input.media.mime],
        |r| Ok((physical(r)?, r.get::<_, String>(6)?, r.get::<_, String>(7)?)),
    )
    .map_err(save::sql_error)?
    .collect::<rusqlite::Result<Vec<_>>>()
    .map_err(save::sql_error)
}

pub(super) fn add(
    db: &Connection,
    project: &str,
    requested: Option<&str>,
    command: &str,
    input: &Input,
    now: i64,
    file: impl Fn(&Physical, bool) -> Result<(), String>,
) -> Result<(String, String, bool), String> {
    let destination = format!("assets/{}", input.deposit_name());
    if let Some(asset) = requested {
        let (_, original) = resolve(db, project, asset, None)?;
        require(original.kind == input.media.kind, "ASSET_TYPE_MISMATCH")?;
        file(&original, false)?;
        let same=db.query_row(&format!("SELECT f.id,f.relative_path,{KIND},f.mime_type,f.file_size,f.hash,v.id FROM asset_library_versions v
            JOIN assets f ON f.id=v.file_asset_id AND f.project_id=v.project_id
            WHERE v.project_id=?1 AND v.asset_id=?2 AND f.hash=?3 AND f.file_size=?4 AND f.deleted_at IS NULL AND (?5=0 OR f.relative_path=?6)
            ORDER BY v.version_no DESC LIMIT 1"),params![project,asset,input.sha256,input.size as i64,input.recovered,destination],
            |r| Ok((physical(r)?,r.get::<_,String>(6)?))).optional().map_err(save::sql_error)?;
        if let Some((physical, version)) = same {
            file(&physical, false)?;
            return Ok((asset.into(), version, false));
        }
    }
    // A legacy project can hold several physical copies of one digest. Select
    // a verified copy. If all matching records fail, preserve their evidence.
    let mut reusable = None;
    let mut unavailable = None;
    for candidate in existing(db, project, input)? {
        if input.recovered && candidate.0.relative != destination {
            continue;
        }
        match file(&candidate.0, false) {
            Ok(()) => {
                reusable = Some(candidate);
                break;
            }
            Err(error) => unavailable = Some(error),
        }
    }
    if reusable.is_none()
        && let Some(error) = unavailable
    {
        return Err(error);
    }
    let physical_id = if let Some((physical, asset, version)) = reusable {
        if requested.is_none() {
            return Ok((asset, version, false));
        }
        physical.id
    } else {
        let physical = Physical {
            id: command.into(),
            relative: destination,
            kind: input.media.kind.into(),
            mime: input.media.mime.into(),
            size: input.size as i64,
            sha256: input.sha256.clone(),
        };
        require(
            !exists(
                db,
                "SELECT EXISTS(SELECT 1 FROM assets WHERE id=?1 OR (project_id=?2 AND relative_path=?3))",
                params![physical.id, project, physical.relative],
            )?,
            DUPLICATE,
        )?;
        file(&physical, true)?;
        write(db,"INSERT INTO assets(id,project_id,asset_type,file_name,relative_path,mime_type,file_size,hash,
            availability_status,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'available',?9,?9)",
            params![physical.id,project,physical.kind,input.name,physical.relative,physical.mime,physical.size,physical.sha256,now])?;
        physical.id
    };
    let asset = requested.unwrap_or(&physical_id);
    if requested.is_none() {
        write(
            db,
            "INSERT INTO asset_library_items(asset_id,project_id,title,created_at,updated_at) VALUES(?1,?2,?3,?4,?4)",
            params![asset, project, input.name.trim(), now],
        )?;
    }
    let version:i64=db.query_row("SELECT coalesce(max(version_no),0)+1 FROM asset_library_versions WHERE asset_id=?1 AND project_id=?2",
        params![asset,project],|r|r.get(0)).map_err(save::sql_error)?;
    let (width, height) = input
        .dimensions
        .map_or((None, None), |(w, h)| (Some(w), Some(h)));
    write(db,"INSERT INTO asset_library_versions(id,asset_id,project_id,file_asset_id,version_no,source_name,width,height,created_at)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",params![command,asset,project,physical_id,version,input.name,width,height,now])?;
    Ok((asset.into(), command.into(), true))
}

fn metadata(db: &Connection, project: &str, id: &str) -> Result<Value, String> {
    db.query_row("SELECT json_object('title',title,'description',description) FROM asset_library_items WHERE project_id=?1 AND asset_id=?2",
        params![project,id],|r|r.get::<_,String>(0)).optional().map_err(save::sql_error)?.ok_or(SCOPE)
        .and_then(|raw| serde_json::from_str(&raw).map_err(|_| "HISTORY_INVALID")).map_err(str::to_owned)
}

fn add_reference(
    db: &Connection,
    project: &str,
    reference: &Reference,
    now: i64,
    verify: impl Fn(&Physical) -> Result<(), String>,
) -> Result<Value, String> {
    let Reference {
        id,
        asset_id,
        target_type,
        target_id,
        usage_role,
        ..
    } = reference;
    require(
        ids::valid_id(asset_id) && ids::valid_id(target_id) && name(usage_role, 100),
        INVALID,
    )?;
    let refs = typed::unions(db)?;
    require(
        !exists(
            db,
            &format!(
                "SELECT EXISTS(SELECT 1 FROM ({refs}) WHERE id=?2 OR (project_id=?1
        AND asset_id=?3 AND target_id=?4 AND target_type=?5 AND usage_role=?6 AND deleted_at IS NULL
        AND version_id IS ?7))"
            ),
            params![
                project,
                id,
                asset_id,
                target_id,
                target_type,
                usage_role.trim(),
                reference.version_id
            ],
        )?,
        DUPLICATE,
    )?;
    if !matches!(target_type.as_str(), "work" | "document") {
        return typed::insert(db, project, reference, now, verify);
    }
    require(
        reference.version_id.is_none() && reference.target_revision.is_none(),
        INVALID,
    )?;
    resolve(db, project, asset_id, None)?;
    match target_type.as_str() {
        "work"=>write(db,"INSERT INTO asset_work_links(id,project_id,asset_id,work_id,usage_role,created_at)
            SELECT ?1,?2,?3,w.id,?5,?6 FROM works w WHERE w.project_id=?2 AND w.id=?4
            AND w.deleted_at IS NULL AND w.archived_at IS NULL",
            params![id,project,asset_id,target_id,usage_role.trim(),now])?,
        "document"=>write(db,"INSERT INTO asset_document_links(id,project_id,asset_id,work_id,document_id,usage_role,created_at)
            SELECT ?1,?2,?3,w.id,d.id,?5,?6 FROM documents d JOIN works w ON w.id=d.work_id WHERE w.project_id=?2
            AND d.id=?4 AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived'",
            params![id,project,asset_id,target_id,usage_role.trim(),now])?,
        _=>return Err(INVALID.into()),
    }
    Ok(
        json!({"id":id,"assetId":asset_id,"targetType":target_type,"targetId":target_id,"usageRole":usage_role.trim()}),
    )
}

fn remove_reference(db: &Connection, project: &str, id: &str, now: i64) -> Result<Value, String> {
    let refs = typed::unions(db)?;
    let previous=db.query_row(&format!("SELECT {REF_JSON} FROM ({refs}) WHERE project_id=?1 AND id=?2 AND deleted_at IS NULL"),
        params![project,id],|r|r.get::<_,String>(0)).optional().map_err(save::sql_error)?.ok_or(SCOPE)?;
    let previous: Value = serde_json::from_str(&previous).map_err(|_| "HISTORY_INVALID")?;
    let sql = match previous["targetType"].as_str() {
        Some("work") => {
            "UPDATE asset_work_links SET deleted_at=max(created_at,?1) WHERE project_id=?2 AND id=?3 AND deleted_at IS NULL"
        }
        Some("document") => {
            "UPDATE asset_document_links SET deleted_at=max(created_at,?1) WHERE project_id=?2 AND id=?3 AND deleted_at IS NULL"
        }
        Some(kind) => {
            typed::retire(db, project, id, kind, now)?;
            return Ok(previous);
        }
        _ => return Err("HISTORY_INVALID".into()),
    };
    write(db, sql, params![now, project, id])?;
    Ok(previous)
}

pub(super) fn availability(
    db: &Connection,
    project: &str,
    file: &Physical,
) -> Result<String, String> {
    db.query_row(
        "SELECT availability_status FROM assets WHERE id=?1 AND project_id=?2 AND deleted_at IS NULL",
        params![file.id, project],
        |row| row.get(0),
    )
    .map_err(save::sql_error)
}

pub(super) fn set_availability(
    db: &Connection,
    project: &str,
    file: &Physical,
    status: &str,
    now: i64,
) -> Result<(), String> {
    write(
        db,
        "UPDATE assets SET availability_status=?1,revision=revision+1,updated_at=max(updated_at,?2)
        WHERE id=?3 AND project_id=?4 AND deleted_at IS NULL",
        params![status, now, file.id, project],
    )
}

pub(super) fn apply(
    db: &Connection,
    project: &str,
    action: &Action,
    now: i64,
    verify: impl Fn(&Physical) -> Result<(), String>,
) -> Result<(Value, Value), String> {
    match action {
        Action::UpdateAsset {
            id,
            title,
            description,
        } => {
            require(name(title, 256) && text(description, 20000), INVALID)?;
            let before = metadata(db, project, id)?;
            write(db,"UPDATE asset_library_items SET title=?1,description=?2,updated_at=max(updated_at,?3)
                WHERE project_id=?4 AND asset_id=?5",params![title.trim(),description,now,project,id])?;
            Ok((before, metadata(db, project, id)?))
        }
        Action::VerifyAsset { id, version_id } => {
            let (version, physical) = resolve(db, project, id, version_id.as_deref())?;
            let before = availability(db, project, &physical)?;
            let status = match verify(&physical) {
                Ok(()) => "available",
                Err(error) if error == CHANGED => "hash_mismatch",
                Err(error) if error == MISSING => "missing",
                Err(_) => "unverified",
            };
            set_availability(db, project, &physical, status, now)?;
            Ok((
                json!({"version_id":version,"availability":before}),
                json!({"version_id":version,"availability":status}),
            ))
        }
        Action::AddReference { reference } => Ok((
            Value::Null,
            add_reference(db, project, reference, now, verify)?,
        )),
        Action::RemoveReference { id } => {
            Ok((remove_reference(db, project, id, now)?, Value::Null))
        }
    }
}
