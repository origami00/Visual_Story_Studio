//! P1-06 workbench commands. Image paths and immutable versions are owned by D09.
pub(crate) mod geometry;
mod links;
mod read;
#[cfg(test)]
pub(crate) mod tests;
mod types;

use crate::{
    ids,
    save::{Command, Effect, require_one, sql_error},
};
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use types::{Choice, Edit, Image, Map, Receipt};
pub(crate) use types::{Data, Marker, PreviewRequest, Request, ResultData};

const INVALID: &str = "COMMAND_INVALID";
const CONFLICT: &str = "REVISION_CONFLICT";
const MISSING: &str = "TARGET_NOT_FOUND";
const BAD: &str = "HISTORY_INVALID";
const FAILED: &str = "MIGRATION_SQL_FAILED";

pub(crate) fn load(db: &Connection, project: &str) -> Result<Data, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let data = read::data(&tx, project)?;
    tx.commit().map_err(sql_error)?;
    Ok(data)
}

fn scoped(existing: &[Choice], id: Option<&str>) -> Result<(), String> {
    if id.is_none_or(|id| existing.iter().any(|r| r.id == id && !r.archived)) {
        Ok(())
    } else {
        Err(MISSING.into())
    }
}
fn label(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}
fn text(value: &str) -> bool {
    value.len() <= 128 * 1024 && !value.contains('\0')
}
fn checked(valid: bool) -> Result<(), String> {
    valid.then_some(()).ok_or_else(|| INVALID.into())
}

fn image_version(db: &Connection, project: &str, image: &Image) -> Result<(), String> {
    let available: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM asset_library_versions v
          JOIN assets f ON f.id=v.file_asset_id AND f.project_id=v.project_id
          JOIN assets a ON a.id=v.asset_id AND a.project_id=v.project_id
          WHERE v.id=?1 AND v.asset_id=?2 AND v.project_id=?3 AND a.deleted_at IS NULL
          AND f.deleted_at IS NULL AND f.availability_status='available'
          AND lower(f.mime_type) IN ('image/png','image/jpeg','image/gif','image/webp'))",
            params![image.asset_version_id, image.asset_id, project],
            |row| row.get(0),
        )
        .map_err(sql_error)?;
    available
        .then_some(())
        .ok_or_else(|| "请先核对可用的原始图片版本。".into())
}

impl Data {
    fn map(&self, id: &str) -> Result<&Map, String> {
        self.maps
            .iter()
            .find(|map| map.id == id)
            .ok_or_else(|| MISSING.into())
    }

    fn calibrate(
        &self,
        map: &Map,
        calibration: &geometry::Calibration,
    ) -> Result<Vec<Marker>, String> {
        let transform = geometry::Transform::new(calibration)?;
        self.markers
            .iter()
            .filter(|mark| mark.map_id == map.id)
            .map(|mark| {
                let mut fields = mark.fields.clone();
                fields.vertices = fields
                    .vertices
                    .into_iter()
                    .map(|v| transform.vertex(v))
                    .collect::<Result<_, _>>()?;
                if !geometry::validate(fields.geometry_kind, &fields.vertices) {
                    return Err("校准后部分标注无效，请调整锚点。".into());
                }
                Ok(Marker {
                    id: mark.id.clone(),
                    map_id: mark.map_id.clone(),
                    archived: mark.archived,
                    revision: mark.revision,
                    fields,
                })
            })
            .collect()
    }
}

pub(crate) fn preview(
    db: &Connection,
    project: &str,
    request: PreviewRequest,
) -> Result<Vec<Marker>, String> {
    if request.project_id != project {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let data = read::data(&tx, project)?;
    if request.snapshot != data.snapshot {
        return Err(CONFLICT.into());
    }
    let map = data.map(&request.map_id)?;
    if map.image == request.image {
        return Err("请选择另一张图片或不可变版本。".into());
    }
    image_version(&tx, project, &request.image)?;
    let preview = data.calibrate(map, &request.calibration)?;
    tx.commit().map_err(sql_error)?;
    Ok(preview)
}

struct Change {
    id: String,
    target: &'static str,
    before: Value,
}

fn apply(
    data: &Data,
    tx: &Transaction<'_>,
    edit: &Edit,
    transaction: &str,
    now: i64,
) -> Result<Change, String> {
    let project = &data.project_id;
    let change = match edit {
        Edit::LinkMarker {
            map_id,
            marker_id,
            target,
        } => links::attach(data, tx, map_id, marker_id, target, now)?,
        Edit::UnlinkMarker {
            map_id,
            marker_id,
            link_id,
        } => links::detach(data, tx, map_id, marker_id, link_id, now)?,
        Edit::CreateMap { fields, image } => {
            checked(label(&fields.name) && text(&fields.description))?;
            scoped(&data.worlds, fields.world_id.as_deref())?;
            scoped(&data.lore, fields.lore_entity_id.as_deref())?;
            image_version(tx, project, image)?;
            let id = ids::new_id()?;
            require_one(tx.execute(
                "INSERT INTO image_maps(id,project_id,world_id,lore_entity_id,asset_id,asset_version_id,name,description,created_at,updated_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)",
                params![id,project,fields.world_id,fields.lore_entity_id,image.asset_id,image.asset_version_id,fields.name,fields.description,now],
            ))?;
            require_one(tx.execute(
                "INSERT INTO image_map_layers(id,project_id,map_id,name,sort_order,created_at,updated_at)
                 VALUES(?1,?2,?3,'地理标注',0,?4,?4)",params![ids::new_id()?,project,id,now],
            ))?;
            Change {
                id,
                target: "image_map",
                before: Value::Null,
            }
        }
        Edit::UpdateMap { map_id, fields } => {
            let prior = data.map(map_id)?;
            checked(label(&fields.name) && text(&fields.description))?;
            scoped(&data.worlds, fields.world_id.as_deref())?;
            scoped(&data.lore, fields.lore_entity_id.as_deref())?;
            require_one(tx.execute(
                "UPDATE image_maps SET world_id=?3,lore_entity_id=?4,name=?5,description=?6,
                  updated_at=max(updated_at,?7),revision=revision+1 WHERE id=?1 AND project_id=?2",
                params![
                    map_id,
                    project,
                    fields.world_id,
                    fields.lore_entity_id,
                    fields.name,
                    fields.description,
                    now
                ],
            ))?;
            Change {
                id: map_id.clone(),
                target: "image_map",
                before: json!(prior),
            }
        }
        Edit::SaveLayer {
            map_id,
            layer_id,
            name,
            visible,
        } => {
            data.map(map_id)?;
            checked(label(name))?;
            let (id, before) = if let Some(id) = layer_id {
                let layer = data
                    .layers
                    .iter()
                    .find(|layer| layer.id == *id && layer.map_id == *map_id)
                    .ok_or(MISSING)?;
                require_one(tx.execute(
                    "UPDATE image_map_layers SET name=?4,visible=?5,updated_at=max(updated_at,?6),revision=revision+1
                     WHERE id=?1 AND project_id=?2 AND map_id=?3",params![id,project,map_id,name,visible,now],
                ))?;
                (id.clone(), json!(layer))
            } else {
                let count = data
                    .layers
                    .iter()
                    .filter(|layer| layer.map_id == *map_id)
                    .count();
                checked(count < 64)?;
                let id = ids::new_id()?;
                require_one(tx.execute(
                    "INSERT INTO image_map_layers(id,project_id,map_id,name,visible,sort_order,created_at,updated_at)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",params![id,project,map_id,name,visible,count as i64,now],
                ))?;
                (id, Value::Null)
            };
            Change {
                id,
                target: "image_map_layer",
                before,
            }
        }
        Edit::OrderLayers { map_id, layer_ids } => {
            data.map(map_id)?;
            let prior: Vec<_> = data
                .layers
                .iter()
                .filter(|row| row.map_id == *map_id)
                .collect();
            let supplied: BTreeSet<_> = layer_ids.iter().map(String::as_str).collect();
            checked(
                supplied.len() == layer_ids.len()
                    && supplied == prior.iter().map(|row| row.id.as_str()).collect(),
            )?;
            checked(!prior.is_empty())?;
            tx.execute("UPDATE image_map_layers SET sort_order=sort_order+?3 WHERE map_id=?1 AND project_id=?2",
                params![map_id,project,prior.len() as i64]).map_err(sql_error)?;
            for (i, id) in layer_ids.iter().enumerate() {
                require_one(tx.execute(
                    "UPDATE image_map_layers SET sort_order=?4,updated_at=max(updated_at,?5),revision=revision+1
                     WHERE id=?1 AND project_id=?2 AND map_id=?3",
                    params![id,project,map_id,i as i64,now],
                ))?;
            }
            Change {
                id: map_id.clone(),
                target: "image_map",
                before: json!(prior),
            }
        }
        Edit::SaveMarker {
            map_id,
            marker_id,
            fields,
        } => {
            data.map(map_id)?;
            checked(
                label(&fields.name)
                    && text(&fields.note)
                    && geometry::validate(fields.geometry_kind, &fields.vertices),
            )?;
            scoped(&data.lore, fields.lore_entity_id.as_deref())?;
            if !data
                .layers
                .iter()
                .any(|l| l.id == fields.layer_id && l.map_id == *map_id)
            {
                return Err(MISSING.into());
            }
            let vertices = serde_json::to_string(&fields.vertices).map_err(|_| INVALID)?;
            let (id, before) = if let Some(id) = marker_id {
                let prior = data
                    .markers
                    .iter()
                    .find(|m| m.id == *id && m.map_id == *map_id && !m.archived)
                    .ok_or(MISSING)?;
                require_one(tx.execute(
                    "UPDATE image_map_markers SET layer_id=?4,lore_entity_id=?5,name=?6,note=?7,geometry_kind=?8,
                       vertices_json=?9,updated_at=max(updated_at,?10),revision=revision+1
                     WHERE id=?1 AND project_id=?2 AND map_id=?3 AND archived_at IS NULL",
                    params![id,project,map_id,fields.layer_id,fields.lore_entity_id,fields.name,fields.note,fields.geometry_kind.sql(),vertices,now],
                ))?;
                (id.clone(), json!(prior))
            } else {
                checked(
                    data.markers
                        .iter()
                        .filter(|m| m.map_id == *map_id)
                        .take(2001)
                        .count()
                        < 2000,
                )?;
                let id = ids::new_id()?;
                require_one(tx.execute(
                    "INSERT INTO image_map_markers(id,project_id,map_id,layer_id,lore_entity_id,name,note,geometry_kind,vertices_json,created_at,updated_at)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10)",
                    params![id,project,map_id,fields.layer_id,fields.lore_entity_id,fields.name,fields.note,fields.geometry_kind.sql(),vertices,now],
                ))?;
                (id, Value::Null)
            };
            Change {
                id,
                target: "image_map_marker",
                before,
            }
        }
        Edit::ArchiveMarker {
            map_id,
            marker_id,
            archived,
        } => {
            let prior = data
                .markers
                .iter()
                .find(|m| m.id == *marker_id && m.map_id == *map_id && m.archived != *archived)
                .ok_or(MISSING)?;
            require_one(tx.execute(
                "UPDATE image_map_markers SET archived_at=CASE WHEN ?4 THEN max(created_at,?5) ELSE NULL END,
                  updated_at=max(updated_at,?5),revision=revision+1 WHERE id=?1 AND project_id=?2 AND map_id=?3",
                params![marker_id,project,map_id,archived,now],
            ))?;
            Change {
                id: marker_id.clone(),
                target: "image_map_marker",
                before: json!(prior),
            }
        }
        Edit::ReplaceImage {
            map_id,
            image,
            calibration,
        } => {
            let prior = data.map(map_id)?;
            if prior.image == *image {
                return Err("请选择不同的不可变图片版本。".into());
            }
            image_version(tx, project, image)?;
            let transformed = data.calibrate(prior, calibration)?;
            for mark in transformed {
                let vertices = serde_json::to_string(&mark.fields.vertices).map_err(|_| INVALID)?;
                require_one(tx.execute(
                    "UPDATE image_map_markers SET vertices_json=?4,updated_at=max(updated_at,?5),revision=revision+1
                     WHERE id=?1 AND project_id=?2 AND map_id=?3",params![mark.id,project,map_id,vertices,now],
                ))?;
            }
            require_one(tx.execute(
                "UPDATE image_maps SET asset_id=?3,asset_version_id=?4,updated_at=max(updated_at,?5),revision=revision+1
                 WHERE id=?1 AND project_id=?2",
                params![map_id,project,image.asset_id,image.asset_version_id,now],
            ))?;
            require_one(tx.execute(
                "INSERT INTO image_map_calibrations(id,project_id,map_id,old_asset_id,old_asset_version_id,new_asset_id,
                  new_asset_version_id,calibration_json,transaction_id,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![ids::new_id()?,project,map_id,prior.image.asset_id,prior.image.asset_version_id,image.asset_id,
                    image.asset_version_id,serde_json::to_string(calibration).map_err(|_|INVALID)?,transaction,now],
            ))?;
            Change {
                id: map_id.clone(),
                target: "image_map",
                before: json!({"image":prior.image,
                "markers":data.markers.iter().filter(|mark|mark.map_id==*map_id).collect::<Vec<_>>()}),
            }
        }
    };
    Ok(change)
}

pub(crate) fn commit<Pin>(
    db: &mut Connection,
    project: &str,
    actor: &str,
    document_id: &str,
    request: Request,
    pin_image: impl FnOnce(&Connection, &str, &str) -> Result<Pin, String>,
) -> Result<ResultData, String> {
    if request.project_id != project
        || !ids::valid_id(document_id)
        || !ids::valid_id(&request.work_id)
    {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    checked(
        request.snapshot.len() == 64
            && request
                .snapshot
                .bytes()
                .all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')),
    )?;
    let (kind, target, id) = match &request.edit {
        Edit::LinkMarker { .. } => ("map.link_marker", "image_marker_link", None),
        Edit::UnlinkMarker { link_id, .. } => (
            "map.unlink_marker",
            "image_marker_link",
            Some(link_id.as_str()),
        ),
        Edit::CreateMap { .. } => ("map.create", "image_map", None),
        Edit::UpdateMap { map_id, .. } => ("map.edit", "image_map", Some(map_id.as_str())),
        Edit::SaveLayer { layer_id, .. } => {
            ("map.save_layer", "image_map_layer", layer_id.as_deref())
        }
        Edit::OrderLayers { map_id, .. } => {
            ("map.order_layers", "image_map", Some(map_id.as_str()))
        }
        Edit::SaveMarker { marker_id, .. } => {
            ("map.save_marker", "image_map_marker", marker_id.as_deref())
        }
        Edit::ArchiveMarker { marker_id, .. } => (
            "map.archive_marker",
            "image_map_marker",
            Some(marker_id.as_str()),
        ),
        Edit::ReplaceImage { map_id, .. } => {
            ("map.replace_image", "image_map", Some(map_id.as_str()))
        }
    };
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        kind,
        json!({
            "documentId":document_id,"workId":request.work_id,"snapshot":request.snapshot,"edit":request.edit
        }),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    if let Some(result) = command.replay_scoped(&tx, document_id, target, id)? {
        let receipt: Receipt = serde_json::from_value(result).map_err(|_| BAD)?;
        if receipt.project_id != project
            || receipt.command_id != request.command_id
            || receipt.previous_snapshot != request.snapshot
            || !ids::valid_id(&receipt.record_id)
            || id.is_some_and(|id| id != receipt.record_id)
        {
            return Err(BAD.into());
        }
        let data = read::data(&tx, project)?;
        tx.commit().map_err(sql_error)?;
        return Ok(ResultData { data, receipt });
    }
    let valid:bool=tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id WHERE d.id=?1 AND w.id=?2 AND w.project_id=?3 AND d.deleted_at IS NULL AND d.status<>'archived' AND w.deleted_at IS NULL AND w.archived_at IS NULL)",
        params![document_id,request.work_id,project],|row|row.get(0),
    ).map_err(sql_error)?;
    if !valid {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let before = read::data(&tx, project)?;
    if before.snapshot != request.snapshot {
        return Err(CONFLICT.into());
    }
    let image_pin = request
        .image_version()
        .map(|(asset, version)| pin_image(&tx, asset, version))
        .transpose()?;
    let now = ids::now_ms();
    let change = apply(&before, &tx, &request.edit, command.transaction(), now)?;
    let data = read::data(&tx, project)?;
    let receipt = Receipt {
        project_id: project.into(),
        command_id: request.command_id.clone(),
        previous_snapshot: before.snapshot,
        snapshot: data.snapshot.clone(),
        record_id: change.id,
    };
    command.commit_scoped(tx,document_id,change.target,&receipt.record_id,now,Effect {
        result:json!(receipt),forward:json!({"edit":request.edit,"previousSnapshot":receipt.previous_snapshot,"snapshot":receipt.snapshot}),
        inverse:change.before,group:ids::new_id()?,
    })?;
    drop(image_pin);
    Ok(ResultData { data, receipt })
}
