use crate::{
    ids,
    save::{self, Command, Effect},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[cfg(windows)]
mod files;
#[cfg(windows)]
mod recovery;
#[cfg(windows)]
pub(crate) use recovery::{RecoveryList, list_candidates, select_candidate};
mod media;
mod playback;
pub(crate) mod restore;
mod retrieval;
pub(crate) use playback::{Preview as PlaybackPreview, Request as PlaybackRequest};
pub(crate) use retrieval::Receipt as AttachmentReceipt;
mod storage;
#[cfg(windows)]
pub(crate) use files::{AssetPin, Selected};
pub(crate) use storage::typed::{
    Matches as TargetMatches, Query as TargetQuery, search as search_targets, target_projection,
};
#[cfg(test)]
pub(crate) mod fixture;
#[cfg(all(test, windows))]
mod preservation_tests;
#[cfg(test)]
mod tests;

const SCOPE: &str = "ASSET_SCOPE_INVALID";
const CHANGED: &str = "ASSET_FILE_CHANGED";
const MISSING: &str = "ASSET_FILE_MISSING";
const UNAVAILABLE: &str = "ASSET_NOT_AVAILABLE";
const PREVIEW_INVALID: &str = "ASSET_PREVIEW_UNSUPPORTED";
const DUPLICATE: &str = "ASSET_DUPLICATE";
const INVALID: &str = "COMMAND_INVALID";
const MAX_BYTES: u64 = 9_007_199_254_740_991;

pub(crate) fn supports_static_raster(mime: &str, size: u64) -> bool {
    matches!(
        mime,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp"
    ) && (1..=media::MAX_PREVIEW as u64).contains(&size)
}

/// Interpret bytes the caller has already authenticated. No storage location,
/// registration, file capability or project session is accepted here.
pub(crate) fn static_raster_payload(
    mime: &str,
    bytes: &[u8],
) -> Result<(u32, u32, String), String> {
    if !supports_static_raster(mime, bytes.len() as u64)
        || media::identify(bytes).mime != mime
        || !media::static_image(mime, bytes)
    {
        return Err(PREVIEW_INVALID.into());
    }
    let (width, height) = media::dimensions(mime, bytes).ok_or(PREVIEW_INVALID)?;
    Ok((width, height, media::encode(bytes)))
}

struct Input {
    // An explicitly selected project deposit must be registered at its own path.
    recovered: bool,
    name: String,
    size: u64,
    sha256: String,
    media: media::Media,
    dimensions: Option<(u32, u32)>,
}

impl Input {
    fn deposit_name(&self) -> String {
        format!("vss-{}.{}", self.sha256, self.media.extension)
    }
}

pub(crate) struct Physical {
    id: String,
    relative: String,
    kind: String,
    mime: String,
    size: i64,
    sha256: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preview {
    asset_id: String,
    version_id: String,
    mime_type: String,
    bytes_base64: String,
    width: u32,
    height: u32,
}

impl Preview {
    pub(crate) fn raster_for_handoff(&self) -> (&str, &str) {
        (&self.mime_type, &self.bytes_base64)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Graph {
    revision: i64,
    assets: Vec<Value>,
    versions: Vec<Value>,
    references: Vec<Value>,
    targets: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    selected_asset_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    selected_version_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ImportRequest {
    pub(crate) project_id: String,
    document_id: String,
    expected_revision: i64,
    command_id: String,
    pub(crate) token: String,
    asset_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub(crate) project_id: String,
    document_id: String,
    expected_revision: i64,
    command_id: String,
    action: Action,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reference {
    id: String,
    asset_id: String,
    target_type: String,
    target_id: String,
    usage_role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_revision: Option<i64>,
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    UpdateAsset {
        id: String,
        title: String,
        description: String,
    },
    VerifyAsset {
        id: String,
        version_id: Option<String>,
    },
    AddReference {
        reference: Reference,
    },
    RemoveReference {
        id: String,
    },
}

impl Action {
    fn target(&self) -> (&'static str, &'static str, &str) {
        match self {
            Self::UpdateAsset { id, .. } => ("asset.update", "asset", id),
            Self::VerifyAsset { id, .. } => ("asset.verify", "asset", id),
            Self::AddReference { reference } => ("asset_link.add", "asset_link", &reference.id),
            Self::RemoveReference { id } => ("asset_link.remove", "asset_link", id),
        }
    }
}

pub(crate) fn read(db: &Connection, project: &str) -> Result<Graph, String> {
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let graph = storage::graph(&tx, project)?;
    tx.commit().map_err(save::sql_error)?;
    Ok(graph)
}

fn check_revision(db: &Connection, project: &str, revision: i64) -> Result<(), String> {
    require(
        storage::revision(db, project)? == revision,
        "REVISION_CONFLICT",
    )
}

fn increment(db: &Connection, project: &str, revision: i64) -> Result<(), String> {
    save::require_one(db.execute(
        "UPDATE projects SET asset_library_revision=asset_library_revision+1
        WHERE id=?1 AND deleted_at IS NULL AND asset_library_revision=?2",
        params![project, revision],
    ))
}

fn validate_request(document: &str, revision: i64) -> Result<(), String> {
    require(
        ids::valid_id(document) && (0..MAX_BYTES as i64).contains(&revision),
        INVALID,
    )
}

#[cfg(windows)]
pub(crate) fn import_selected(
    db: &mut Connection,
    root: &crate::folder::FolderGuard,
    actor: &str,
    request: &ImportRequest,
    selected: &Selected,
) -> Result<Graph, String> {
    validate_request(&request.document_id, request.expected_revision)?;
    storage::check_document(db, &request.project_id, &request.document_id)?;
    let input = selected.inspect()?;
    // Deny changes to the verified physical file until its D10 receipt commits.
    let pins = std::cell::RefCell::new(Vec::new());
    import(db, actor, request, &input, |file, create| {
        if create {
            selected.copy_to(root, file)?;
        }
        pins.borrow_mut().push(files::verify_pinned(root, file)?);
        Ok(())
    })
}

fn import(
    db: &mut Connection,
    actor: &str,
    request: &ImportRequest,
    input: &Input,
    file: impl Fn(&Physical, bool) -> Result<(), String>,
) -> Result<Graph, String> {
    let ImportRequest {
        project_id,
        document_id,
        expected_revision,
        command_id,
        asset_id,
        ..
    } = request;
    validate_request(document_id, *expected_revision)?;
    require(
        asset_id.as_ref().is_none_or(|id| ids::valid_id(id)) && input.size <= MAX_BYTES,
        INVALID,
    )?;
    // The picker token and native path grant access only for this session. A
    // confirmed retry can present the same bytes from a fresh native selection.
    let mut payload = json!({"document_id":document_id,"expected_revision":expected_revision,"asset_id":asset_id,
        "source_name":input.name,"size":input.size,"sha256":input.sha256,"media":input.media.mime});
    // Keep historical external-picker receipts replayable. A recovery selection
    // explicitly authorizes registration of this particular project deposit.
    if input.recovered {
        payload["recovered_deposit"] = json!(input.deposit_name());
    }
    let command = Command::new(project_id, actor, command_id, "asset.import", payload)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(save::sql_error)?;
    storage::check_document(&tx, project_id, document_id)?;
    if let Some(receipt) = command.replay_scoped(&tx, document_id, "asset", asset_id.as_deref())? {
        require(
            receipt["revision"].as_i64() == Some(expected_revision + 1),
            "HISTORY_INVALID",
        )?;
        let asset = receipt["asset_id"].as_str().ok_or("HISTORY_INVALID")?;
        require(
            receipt["recordId"].as_str() == Some(asset),
            "HISTORY_INVALID",
        )?;
        let version = receipt["version_id"].as_str().ok_or("HISTORY_INVALID")?;
        storage::resolve(&tx, project_id, asset, Some(version))?;
        let graph = select(storage::graph(&tx, project_id)?, asset, version);
        tx.commit().map_err(save::sql_error)?;
        return Ok(graph);
    }
    check_revision(&tx, project_id, *expected_revision)?;
    let now = ids::now_ms();
    let (asset, version, created) = storage::add(
        &tx,
        project_id,
        asset_id.as_deref(),
        command_id,
        input,
        now,
        file,
    )?;
    increment(&tx, project_id, *expected_revision)?;
    let graph = select(storage::graph(&tx, project_id)?, &asset, &version);
    command.commit_scoped(
        tx,
        document_id,
        "asset",
        &asset,
        now,
        Effect {
            group: ids::new_id()?,
            result: json!({"recordId":asset,"asset_id":asset,"version_id":version,"revision":graph.revision}),
            forward: json!({"asset_id":asset,"version_id":version,"recorded_version":created}),
            inverse: json!({"retains_original":true,"reused_version":!created}),
        },
    )?;
    Ok(graph)
}

pub(crate) fn mutate(
    db: &mut Connection,
    actor: &str,
    request: &Request,
    verify: impl Fn(&Physical) -> Result<(), String>,
) -> Result<Graph, String> {
    let Request {
        project_id,
        document_id,
        expected_revision,
        command_id,
        action,
    } = request;
    let (kind, target_type, id) = action.target();
    validate_request(document_id, *expected_revision)?;
    require(ids::valid_id(id), INVALID)?;
    let command = Command::new(
        project_id,
        actor,
        command_id,
        kind,
        json!({"document_id":document_id,"expected_revision":expected_revision,"action":action}),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(save::sql_error)?;
    storage::check_document(&tx, project_id, document_id)?;
    if let Some(receipt) = command.replay_scoped(&tx, document_id, target_type, Some(id))? {
        require(
            receipt["revision"].as_i64() == Some(expected_revision + 1)
                && receipt["entity_id"].as_str() == Some(id),
            "HISTORY_INVALID",
        )?;
        let graph = storage::graph(&tx, project_id)?;
        tx.commit().map_err(save::sql_error)?;
        return Ok(graph);
    }
    check_revision(&tx, project_id, *expected_revision)?;
    let now = ids::now_ms();
    let (before, after) = storage::apply(&tx, project_id, action, now, verify)?;
    increment(&tx, project_id, *expected_revision)?;
    let graph = storage::graph(&tx, project_id)?;
    command.commit_scoped(
        tx,
        document_id,
        target_type,
        id,
        now,
        Effect {
            group: ids::new_id()?,
            result: json!({"entity_id":id,"revision":graph.revision}),
            forward: json!({"entity":after}),
            inverse: json!({"entity":before}),
        },
    )?;
    Ok(graph)
}

#[cfg(windows)]
pub(crate) fn pin_file(
    root: &crate::folder::FolderGuard,
    physical: &Physical,
) -> Result<AssetPin, String> {
    files::verify_pinned(root, physical)
}

#[cfg(all(windows, test))]
pub(crate) fn verify_file(
    root: &crate::folder::FolderGuard,
    physical: &Physical,
) -> Result<(), String> {
    files::verify(root, physical)
}

#[cfg(windows)]
pub(crate) fn preview(
    db: &Connection,
    root: &crate::folder::FolderGuard,
    project: &str,
    asset: &str,
    version: Option<&str>,
) -> Result<Preview, String> {
    let (version_id, physical) = storage::resolve(db, project, asset, version)?;
    let image = files::image(root, &physical)?;
    Ok(Preview {
        asset_id: asset.into(),
        version_id,
        mime_type: physical.mime,
        bytes_base64: media::encode(&image.bytes),
        width: image.width,
        height: image.height,
    })
}

#[cfg(windows)]
pub(crate) fn preview_handoff(
    db: &Connection,
    root: &crate::folder::FolderGuard,
    project: &str,
    asset: &str,
    version: &str,
) -> Result<Preview, String> {
    let (version_id, physical) = storage::resolve(db, project, asset, Some(version))?;
    let image = files::image(root, &physical)?;
    let shared = media::handoff::pixels(&physical.mime, &image.bytes)?;
    Ok(Preview {
        asset_id: asset.into(),
        version_id,
        mime_type: physical.mime,
        bytes_base64: media::encode(&shared),
        width: image.width,
        height: image.height,
    })
}

#[cfg(windows)]
pub(crate) fn preview_playback(
    db: &Connection,
    root: &crate::folder::FolderGuard,
    project: &str,
    request: &PlaybackRequest,
) -> Result<PlaybackPreview, String> {
    playback::preview(db, project, request, |physical| {
        files::preview_bytes(root, physical, playback::MAX_BYTES).map(|(_pin, bytes)| bytes)
    })
}

#[cfg(windows)]
pub(crate) fn authorize_attachment(
    db: &Connection,
    project: &str,
    request: &PlaybackRequest,
) -> Result<(), String> {
    retrieval::authorize(db, project, request)
}

#[cfg(windows)]
pub(crate) fn copy_attachment(
    db: &Connection,
    root: &crate::folder::FolderGuard,
    project: &str,
    request: &PlaybackRequest,
    destination: &crate::folder::FolderGuard,
) -> Result<AttachmentReceipt, String> {
    retrieval::retrieve(db, project, request, |physical, name| {
        files::copy_attachment(root, physical, destination, name)
    })
}

#[cfg(windows)]
pub(crate) fn verify_image(
    db: &Connection,
    root: &crate::folder::FolderGuard,
    project: &str,
    asset: &str,
    version: &str,
) -> Result<(u32, u32), String> {
    let (_, physical) = storage::resolve(db, project, asset, Some(version))?;
    let image = files::image(root, &physical)?;
    Ok((image.width, image.height))
}

fn select(mut graph: Graph, asset: &str, version: &str) -> Graph {
    graph.selected_asset_id = Some(asset.into());
    graph.selected_version_id = Some(version.into());
    graph
}

fn require(test: bool, error: &str) -> Result<(), String> {
    if test { Ok(()) } else { Err(error.to_owned()) }
}

fn text(value: &str, max: usize) -> bool {
    value.chars().count() <= max
        && !value
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\r' | '\n' | '\t'))
}

fn name(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control) && text(value, max)
}

#[cfg(windows)]
pub(crate) fn pin_image(
    db: &Connection,
    root: &crate::folder::FolderGuard,
    project: &str,
    asset: &str,
    version: &str,
) -> Result<AssetPin, String> {
    let (_, physical) = storage::resolve(db, project, asset, Some(version))?;
    Ok(files::image(root, &physical)?.pin)
}

#[cfg(windows)]
pub(crate) fn pin_version(
    db: &Connection,
    root: &crate::folder::FolderGuard,
    project: &str,
    asset: &str,
    version: &str,
) -> Result<AssetPin, String> {
    let (_, physical) = storage::resolve(db, project, asset, Some(version))?;
    pin_file(root, &physical)
}

pub(crate) fn edit_media(
    db: &Connection,
    project: &str,
    asset: &str,
    version: &str,
) -> Result<Physical, String> {
    storage::resolve(db, project, asset, Some(version)).map(|(_, file)| file)
}

impl Physical {
    pub(crate) fn edit_media_identity(&self) -> Result<(u64, &str), String> {
        let size = u64::try_from(self.size)
            .ok()
            .filter(|size| *size <= MAX_BYTES)
            .ok_or(INVALID)?;
        Ok((size, &self.sha256))
    }
}

#[cfg(windows)]
pub(crate) fn inspect_edit_media(
    root: &crate::folder::FolderGuard,
    physical: &Physical,
    full: bool,
) -> Result<(), String> {
    if full {
        files::verify(root, physical)
    } else {
        files::verify_presence(root, physical)
    }
}
