use super::{BAD, INVALID, MISSING, PROJECT_ENV, checked, generator, name, read, types::*};
use crate::{ids, maps::geometry::validate, save::require_one};
use rusqlite::{Transaction, params};
use serde_json::{Value, json};

pub(super) struct Changed {
    pub id: String,
    pub target: &'static str,
    pub prior: Value,
}

impl Data {
    pub(super) fn atlas(&self, id: &str) -> Result<&Atlas, String> {
        self.atlases
            .iter()
            .find(|a| a.frame.id == id)
            .ok_or_else(|| MISSING.into())
    }
    fn feature(&self, atlas: &str, id: &str) -> Result<&Feature, String> {
        self.features
            .iter()
            .find(|feature| feature.atlas_id == atlas && feature.id == id)
            .ok_or_else(|| MISSING.into())
    }
    fn valid_fields(&self, fields: &Fields) -> Result<(), String> {
        checked(
            name(&fields.name)
                && fields.description.len() <= 128 * 1024
                && !fields.description.contains('\0')
                && validate(fields.feature_type.kind(), &fields.vertices),
        )?;
        if let Some(lore) = &fields.lore_entity_id
            && !self
                .lore
                .iter()
                .any(|entity| entity.id == *lore && !entity.archived)
        {
            return Err(MISSING.into());
        }
        Ok(())
    }
}

struct Versions<'a, 'db> {
    data: &'a Data,
    tx: &'a Transaction<'db>,
    transaction: &'a str,
    now: i64,
}
impl Versions<'_, '_> {
    fn check_capacity(&self, atlas: &str, added: usize) -> Result<(), String> {
        let count = self
            .data
            .features
            .iter()
            .filter(|feature| feature.atlas_id == atlas)
            .count();
        checked(count + added <= 1000)
    }
    fn snapshot(
        &self,
        id: &str,
        next: i64,
        kind: &str,
        reason: &str,
        fields: &Fields,
    ) -> Result<(), String> {
        let parent = self
            .data
            .history
            .iter()
            .find(|history| history.feature_id == id && history.revision == next - 1);
        if next > 1 && parent.is_none() {
            return Err(BAD.into());
        }
        let raw = serde_json::to_string(fields).map_err(|_| INVALID)?;
        let hash = read::digest(raw.as_bytes());
        require_one(self.tx.execute(
            "INSERT INTO revisions(id,environment_id,project_id,subject_type,subject_id,revision_number,
             parent_revision_id,transaction_id,revision_kind,operation_summary,snapshot_scope,snapshot_schema_version,
             snapshot_json,snapshot_hash,integrity_status,source,created_at)
             VALUES(?1,?2,?3,'atlas_feature',?4,?5,?6,?7,?8,?9,'entity',1,?10,?11,'verified','user',?12)",
            params![ids::new_id()?,PROJECT_ENV,self.data.project_id,id,next,parent.map(|r|&r.id),self.transaction,kind,reason,raw,hash,self.now],
        ))
    }
    fn create(
        &self,
        atlas: &str,
        fields: &Fields,
        generation: Option<&str>,
    ) -> Result<String, String> {
        let id = ids::new_id()?;
        let vertices = serde_json::to_string(&fields.vertices).map_err(|_| INVALID)?;
        require_one(self.tx.execute(
            "INSERT INTO atlas_features(id,project_id,atlas_id,generation_id,lore_entity_id,feature_type,name,description,
                vertices_json,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10)",
            params![id,self.data.project_id,atlas,generation,fields.lore_entity_id,fields.feature_type.sql(),fields.name,fields.description,
                vertices,self.now],
        ))?;
        let reason = if generation.is_some() {
            "确认图面生成"
        } else {
            "新增地理对象"
        };
        self.snapshot(&id, 1, "initial", reason, fields)?;
        Ok(id)
    }
    fn update(
        &self,
        prior: &Feature,
        fields: &Fields,
        kind: &str,
        reason: &str,
    ) -> Result<(), String> {
        let vertices = serde_json::to_string(&fields.vertices).map_err(|_| INVALID)?;
        require_one(self.tx.execute(
            "UPDATE atlas_features SET lore_entity_id=?4,feature_type=?5,name=?6,description=?7,vertices_json=?8,
                updated_at=max(updated_at,?9),revision=revision+1
             WHERE id=?1 AND project_id=?2 AND atlas_id=?3 AND revision=?10 AND archived_at IS NULL",
            params![prior.id,self.data.project_id,prior.atlas_id,fields.lore_entity_id,fields.feature_type.sql(),fields.name,
                fields.description,vertices,self.now,prior.revision],
        ))?;
        self.snapshot(&prior.id, prior.revision + 1, kind, reason, fields)
    }
    fn archive(&self, prior: &Feature, archived: bool) -> Result<(), String> {
        let change = || {
            require_one(self.tx.execute(
            "UPDATE atlas_features SET archived_at=CASE WHEN ?4 THEN max(created_at,?5) ELSE NULL END,
               updated_at=max(updated_at,?5),revision=revision+1 WHERE id=?1 AND project_id=?2 AND atlas_id=?3 AND revision=?6",
            params![prior.id,self.data.project_id,prior.atlas_id,archived,self.now,prior.revision],
        ))
        };
        if archived {
            self.snapshot(
                &prior.id,
                prior.revision + 1,
                "manual",
                "归档地理对象",
                &prior.fields,
            )?;
            change()
        } else {
            change()?;
            self.snapshot(
                &prior.id,
                prior.revision + 1,
                "manual",
                "恢复归档对象",
                &prior.fields,
            )
        }
    }
}

pub(super) fn apply(
    data: &Data,
    tx: &Transaction<'_>,
    edit: &Edit,
    transaction: &str,
    now: i64,
    verified_frame: Option<(&str, &str)>,
) -> Result<Changed, String> {
    let versions = Versions {
        data,
        tx,
        transaction,
        now,
    };
    let project = &data.project_id;
    let change = match edit {
        Edit::CreateAtlas {
            map_id,
            name: title,
        } => {
            checked(name(title))?;
            let frame = data.maps.iter().find(|m| m.id == *map_id).ok_or(MISSING)?;
            if verified_frame != Some((frame.asset_id.as_str(), frame.asset_version_id.as_str())) {
                return Err("已核验的底图版本有变化，请重新选择。".into());
            }
            checked(!data.atlases.iter().any(|a| {
                a.map_id == *map_id && a.frame.asset_version_id == frame.asset_version_id
            }))?;
            let id = ids::new_id()?;
            require_one(tx.execute(
               "INSERT INTO map_atlases(id,project_id,map_id,world_id,asset_id,asset_version_id,name,created_at)
                VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
               params![id,project,map_id,frame.world_id,frame.asset_id,frame.asset_version_id,title,now],
            ))?;
            Changed {
                id,
                target: "map_atlas",
                prior: Value::Null,
            }
        }
        Edit::SaveFeature {
            atlas_id,
            feature_id,
            fields,
        } => {
            data.atlas(atlas_id)?;
            data.valid_fields(fields)?;
            let (id, prior) = if let Some(id) = feature_id {
                let before = data.feature(atlas_id, id)?;
                if before.archived {
                    return Err(MISSING.into());
                }
                versions.update(before, fields, "manual", "保存地理对象")?;
                (id.clone(), json!(before))
            } else {
                versions.check_capacity(atlas_id, 1)?;
                (versions.create(atlas_id, fields, None)?, Value::Null)
            };
            Changed {
                id,
                target: "atlas_feature",
                prior,
            }
        }
        Edit::ArchiveFeature {
            atlas_id,
            feature_id,
            archived,
        } => {
            let feature = data.feature(atlas_id, feature_id)?;
            checked(feature.archived != *archived)?;
            versions.archive(feature, *archived)?;
            Changed {
                id: feature_id.clone(),
                target: "atlas_feature",
                prior: json!(feature),
            }
        }
        Edit::RestoreVersion {
            atlas_id,
            feature_id,
            version_id,
        } => {
            let feature = data.feature(atlas_id, feature_id)?;
            let source = data
                .history
                .iter()
                .find(|row| row.id == *version_id && row.feature_id == *feature_id)
                .ok_or(MISSING)?;
            checked(!feature.archived && source.revision < feature.revision)?;
            data.valid_fields(&source.fields)?;
            versions.update(feature, &source.fields, "post_restore", "从已核验版本恢复")?;
            Changed {
                id: feature_id.clone(),
                target: "atlas_feature",
                prior: json!(feature),
            }
        }
        Edit::ConfirmGeneration {
            atlas_id,
            recipe,
            token,
        } => {
            data.atlas(atlas_id)?;
            let proposed = generator::generate(atlas_id, &data.snapshot, recipe, &data.features)?;
            if proposed.token != *token {
                return Err("生成草案已变化，请重新生成预览。".into());
            }
            versions.check_capacity(atlas_id, proposed.candidates.len())?;
            let id = ids::new_id()?;
            require_one(tx.execute(
                "INSERT INTO atlas_generations(id,project_id,atlas_id,recipe_json,recipe_version,candidate_hash,transaction_id,created_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![id,project,atlas_id,serde_json::to_string(recipe).map_err(|_|INVALID)?,generator::version(recipe),
                    read::digest(&serde_json::to_vec(&proposed.candidates).map_err(|_|INVALID)?),transaction,now],
            ))?;
            for fields in proposed.candidates {
                versions.create(atlas_id, &fields, Some(&id))?;
            }
            Changed {
                id,
                target: "atlas_generation",
                prior: Value::Null,
            }
        }
    };
    Ok(change)
}
