//! A path-free OpenTimelineIO V1 track derived from the saved work shot list.
//! Schemas: ASWF OpenTimelineIO serialized data documentation and MissingReference.1 baseline.
use super::{Pin, store};
use crate::{asset_library, ids, save::sql_error};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

const INVALID: &str = "EDIT_EXCHANGE_INVALID";
const BLOCKED: &str = "EDIT_EXCHANGE_BLOCKED";
const LIMIT: &str = "EDIT_EXCHANGE_LIMIT";
const SCOPED: &str = "EDIT_EXCHANGE_SCOPE";
const MAX_EXACT_FRAME: u128 = serde_jcs::MAX_SAFE_INTEGER as u128;
const MAX_CLIPS: usize = 4096;
const MAX_MEDIA_HASH_BYTES: u64 = 64 * 1024 * 1024;
const MEDIA_KEY: &str = "DEFAULT_MEDIA";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Rate {
    pub numerator: u32,
    pub denominator: u32,
}

impl Rate {
    fn nominal(self) -> Option<u32> {
        match (self.numerator, self.denominator) {
            (24 | 25 | 30 | 48 | 50 | 60, 1) => Some(self.numerator),
            (24000 | 30000 | 60000, 1001) => Some(self.numerator / 1000),
            _ => None,
        }
    }

    // Frame boundaries use cumulative shot milliseconds, with exact half-up rounding.
    fn frame(self, elapsed_ms: u128) -> u128 {
        let divisor = 1000 * u128::from(self.denominator);
        (elapsed_ms * u128::from(self.numerator) + divisor / 2) / divisor
    }

    fn rational_time(self, frame: u128) -> Value {
        json!({
            "OTIO_SCHEMA":"RationalTime.1",
            "value":frame as u64,
            "rate":f64::from(self.numerator)/f64::from(self.denominator)
        })
    }
}

fn timecode(frame: u128, nominal: u32) -> String {
    let fps = u128::from(nominal);
    let seconds = frame / fps;
    let days = seconds / 86_400;
    let clock = format!(
        "{:02}:{:02}:{:02}:{:02}",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60,
        frame % fps
    );
    if days == 0 {
        clock
    } else {
        format!("{days}日 + {clock}")
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    pub work_id: String,
    pub document_id: String,
    pub shot_revision: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate: Option<Rate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<Purpose>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Purpose {
    ProductionPreflight,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PinProblem {
    asset_id: String,
    version_id: String,
    usage_role: String,
    state: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Row {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    shot_id: Option<String>,
    start_frame: Option<String>,
    end_frame: Option<String>,
    in_timecode: Option<String>,
    out_timecode: Option<String>,
    issue: Option<&'static str>,
    pins: usize,
    offline_pins: usize,
    unchecked_pins: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pin_problems: Vec<PinProblem>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preview {
    title: String,
    rate: Option<Rate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shot_revision: Option<i64>,
    clips: Vec<Row>,
    total_frames: Option<String>,
    total_timecode: Option<String>,
    pub file_name: Option<String>,
    pub seal: Option<String>,
}

pub(crate) struct Rendered {
    pub preview: Preview,
    payload: Vec<u8>,
}

#[derive(Clone)]
struct Evidence {
    title: Option<String>,
    version: Option<i64>,
    mime_type: Option<String>,
    bytes: Option<u64>,
    sha256: Option<String>,
    state: &'static str,
}

fn health(error: &str) -> &'static str {
    match error {
        "ASSET_FILE_MISSING" => "missing",
        "ASSET_FILE_CHANGED" => "changed",
        _ => "unavailable",
    }
}

fn evidence(
    db: &Connection,
    graph: &super::Graph,
    project: &str,
    pin: &Pin,
    remaining: &mut u64,
    check: &mut impl FnMut(&asset_library::Physical, bool) -> Result<(), String>,
) -> Evidence {
    let version = graph
        .assets
        .iter()
        .find(|v| v.asset_id == pin.asset_id && v.version_id == pin.version_id);
    let mut result = Evidence {
        title: version.map(|v| v.title.clone()),
        version: version.map(|v| v.version),
        mime_type: version.map(|v| v.mime_type.clone()),
        bytes: None,
        sha256: None,
        state: "unregistered",
    };
    if version.is_some()
        && let Ok(file) = asset_library::edit_media(db, project, &pin.asset_id, &pin.version_id)
    {
        let Ok((size, hash)) = file.edit_media_identity() else {
            return result;
        };
        result.bytes = Some(size);
        result.sha256 = Some(hash.to_owned());
        let full = size <= *remaining;
        if full {
            *remaining -= size
        }
        result.state = match check(&file, full) {
            Ok(()) if full => "hash_verified",
            Ok(()) => "present_hash_unchecked",
            Err(reason) => health(&reason),
        };
    }
    result
}

fn clip(shot: &super::Shot, start: u128, end: u128, rate: Rate, pins: Vec<Value>) -> Value {
    json!({
        "OTIO_SCHEMA":"Clip.2",
        "metadata":{"vss":{"shotId":shot.id,"productionStatus":shot.production_status,
            "timelineInFrame":start as u64,"timelineOutFrameExclusive":end as u64,
            "authorDurationMs":shot.duration_ms,"sourceInAuthored":false,"pinnedMedia":pins}},
        "name":shot.title,"source_range":{"OTIO_SCHEMA":"TimeRange.1",
            "start_time":rate.rational_time(0),"duration":rate.rational_time(end-start)},
        "enabled":true,"effects":[],"markers":[],
        "active_media_reference_key":MEDIA_KEY,
        "media_references":{(MEDIA_KEY):{"OTIO_SCHEMA":"MissingReference.1",
            "name":"","metadata":{},"available_range":null,"available_image_bounds":null}}
    })
}

fn timeline(title: &str, rate: Rate, revision: i64, total: u128, clips: Vec<Value>) -> Value {
    json!({
        "OTIO_SCHEMA":"Timeline.1","name":title,"global_start_time":rate.rational_time(0),
        "metadata":{"vss":{"shotRevision":revision,"frameRate":rate,"timelineDurationFrames":total as u64,
            "rounding":"cumulative_half_up","timecode":"non_drop_days","media":"manual_relink"}},
        "tracks":{"OTIO_SCHEMA":"Stack.1","metadata":{},"name":"Tracks",
            "source_range":null,"enabled":true,"effects":[],"markers":[],
            "children":[{"OTIO_SCHEMA":"Track.1","metadata":{},"name":"V1","kind":"Video",
                "source_range":null,"enabled":true,"effects":[],"markers":[],"children":clips}]}
    })
}

pub(crate) fn render(
    db: &Connection,
    project: &str,
    request: &Request,
    mut check: impl FnMut(&asset_library::Physical, bool) -> Result<(), String>,
) -> Result<Rendered, String> {
    let exchange = match (&request.purpose, request.rate) {
        (None, Some(rate)) => Some((rate, rate.nominal().ok_or(INVALID)?)),
        (Some(Purpose::ProductionPreflight), None) => None,
        _ => return Err(INVALID.into()),
    };
    if request.project_id != project
        || !ids::valid_id(&request.work_id)
        || !ids::valid_id(&request.document_id)
        || request.shot_revision < 0
    {
        return Err(INVALID.into());
    }
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let valid:bool=tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM documents WHERE id=?1 AND work_id=?2 AND deleted_at IS NULL AND status<>'archived')",
        params![request.document_id,request.work_id],|r|r.get(0)).map_err(sql_error)?;
    if !valid {
        return Err(SCOPED.into());
    }
    let graph = store::load(&tx, project, &request.work_id)?;
    if graph.revision != request.shot_revision {
        return Err("REVISION_CONFLICT".into());
    }
    if graph.shots.is_empty() {
        return Err(INVALID.into());
    }
    if graph.shots.len() > MAX_CLIPS {
        return Err(LIMIT.into());
    }
    let mut elapsed = Some(0u128);
    let mut rows = Vec::with_capacity(graph.shots.len());
    let mut clips = Vec::with_capacity(graph.shots.len());
    let mut cached = HashMap::new();
    let mut remaining = MAX_MEDIA_HASH_BYTES;
    for shot in &graph.shots {
        let (start, end, issue) = if let Some((rate, _)) = exchange {
            let start = elapsed.map(|ms| rate.frame(ms));
            elapsed = elapsed
                .zip(shot.duration_ms)
                .map(|(ms, duration)| ms + duration as u128);
            let end = elapsed.map(|ms| rate.frame(ms));
            let issue = match (shot.duration_ms, start, end) {
                (None, _, _) => Some("镜头时长未定。"),
                (_, None, _) => Some("前序镜头时长未定。"),
                (_, Some(a), Some(b)) if a == b => Some("在所选帧率下不足一帧。"),
                (_, _, Some(b)) if b > MAX_EXACT_FRAME => {
                    Some("累计帧数超出可无损交换的整数范围。")
                }
                _ => None,
            };
            (start, end, issue)
        } else {
            (
                None,
                None,
                shot.duration_ms.is_none().then_some("镜头时长未定。"),
            )
        };
        let mut offline = 0;
        let mut unchecked = 0;
        let mut problems = Vec::new();
        let pins = shot
            .pins
            .iter()
            .filter_map(|pin| {
                let item = cached
                    .entry((pin.asset_id.as_str(), pin.version_id.as_str()))
                    .or_insert_with(|| {
                        evidence(&tx, &graph, project, pin, &mut remaining, &mut check)
                    });
                match item.state {
                    "hash_verified" => {}
                    "present_hash_unchecked" => unchecked += 1,
                    _ => offline += 1,
                }
                if exchange.is_none() && item.state != "hash_verified" {
                    problems.push(PinProblem {
                        asset_id: pin.asset_id.clone(),
                        version_id: pin.version_id.clone(),
                        usage_role: pin.usage_role.clone(),
                        state: item.state,
                    });
                }
                exchange.is_some().then(|| json!({"assetId":pin.asset_id,"versionId":pin.version_id,"usageRole":pin.usage_role,
                "assetTitle":item.title,"versionNumber":item.version,"mimeType":item.mime_type,
                "registeredBytes":item.bytes,"registeredSha256":item.sha256,"fileState":item.state}))
            })
            .collect();
        if issue.is_none()
            && let (Some(start), Some(end), Some((rate, _))) = (start, end, exchange)
        {
            clips.push(clip(shot, start, end, rate, pins));
        }
        rows.push(Row {
            name: shot.title.clone(),
            shot_id: exchange.is_none().then(|| shot.id.clone()),
            start_frame: start.map(|x| x.to_string()),
            end_frame: end.map(|x| x.to_string()),
            in_timecode: start
                .zip(exchange)
                .map(|(x, (_, nominal))| timecode(x, nominal)),
            out_timecode: end
                .zip(exchange)
                .map(|(x, (_, nominal))| timecode(x, nominal)),
            issue,
            pins: shot.pins.len(),
            offline_pins: offline,
            unchecked_pins: unchecked,
            pin_problems: problems,
        });
    }
    let total = elapsed.zip(exchange).map(|(ms, (rate, _))| rate.frame(ms));
    let ready = rows.iter().all(|row| row.issue.is_none());
    let (file_name, seal, payload) = if ready && let Some((rate, _)) = exchange {
        let total = total.ok_or(BLOCKED)?;
        let mut payload = serde_json::to_vec_pretty(&timeline(
            &graph.work_title,
            rate,
            graph.revision,
            total,
            clips,
        ))
        .map_err(|_| INVALID)?;
        payload.push(b'\n');
        if payload.len() > 24 * 1024 * 1024 {
            return Err(LIMIT.into());
        }
        let mut digest = Sha256::new();
        digest.update(b"vss.otio.edit-exchange.v1\0");
        digest.update(serde_json::to_vec(request).map_err(|_| INVALID)?);
        digest.update(&payload);
        let seal = format!("{:x}", digest.finalize());
        (
            Some(format!("edit-timeline-{}.otio", &seal[..20])),
            Some(seal),
            payload,
        )
    } else {
        (None, None, Vec::new())
    };
    tx.commit().map_err(sql_error)?;
    Ok(Rendered {
        preview: Preview {
            title: graph.work_title,
            rate: request.rate,
            shot_revision: exchange.is_none().then_some(graph.revision),
            clips: rows,
            total_frames: total.map(|x| x.to_string()),
            total_timecode: total
                .zip(exchange)
                .map(|(x, (_, nominal))| timecode(x, nominal)),
            file_name,
            seal,
        },
        payload,
    })
}

impl Rendered {
    pub(crate) fn into_publication(self, seal: &str) -> Result<(String, Vec<u8>), String> {
        let actual = self.preview.seal.ok_or(BLOCKED)?;
        if actual != seal {
            return Err("REVISION_CONFLICT".into());
        }
        Ok((self.preview.file_name.ok_or(INVALID)?, self.payload))
    }

    #[cfg(windows)]
    pub(crate) fn publish(
        self,
        folder: &crate::folder::FolderGuard,
        seal: &str,
    ) -> Result<String, String> {
        let (name, payload) = self.into_publication(seal)?;
        let mut payload = Some(payload);
        crate::export::disk::publish_rendered(
            folder,
            std::slice::from_ref(&name),
            None,
            None,
            &std::sync::atomic::AtomicBool::new(false),
            |_| payload.take().ok_or_else(|| INVALID.into()),
        )
        .map_err(|_| "EDIT_EXCHANGE_IO")?;
        Ok(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_fractional_rate_has_no_cumulative_rounding_drift() {
        let rate = Rate {
            numerator: 24,
            denominator: 1,
        };
        assert_eq!([0, 62, 124, 186].map(|ms| rate.frame(ms)), [0, 1, 3, 4]);
        let fractional = Rate {
            numerator: 30000,
            denominator: 1001,
        };
        assert_eq!(fractional.frame(1001), 30);
        assert_eq!(fractional.frame(10_010_000), 300_000);
        assert_eq!(timecode(2_592_017, 30), "1日 + 00:00:00:17");
        assert_eq!(fractional.rational_time(2_592_017)["value"], 2_592_017);
        assert!(
            Rate {
                numerator: 2997,
                denominator: 100
            }
            .nominal()
            .is_none()
        );
    }
}
