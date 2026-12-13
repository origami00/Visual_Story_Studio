//! Offline handoff of a verified saved storyboard and its production associations.
use super::{SCOPE, store};
use crate::{asset_library, ids, save::sql_error, shots};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fmt::Write as _};

const INVALID: &str = "BOARD_HANDOFF_INVALID";
const LIMIT: &str = "BOARD_HANDOFF_LIMIT";
const MISSING: &str = "BOARD_HANDOFF_MISSING";
const MAX_CARDS: usize = 96;
const MAX_RENDER_BYTES: usize = 40 * 1024 * 1024;
const PAGE: &str = r#"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<style>
:root{color:#18312f;background:#edf3f0;font:16px system-ui,sans-serif}
body{margin:0 auto;max-width:1040px;padding:28px}
header{border-bottom:3px solid #17665c;margin-bottom:20px;padding-bottom:8px}
article{background:white;border:1px solid #b6c9c2;border-radius:9px;padding:20px;margin-bottom:16px}
h1,h2,p,dd{overflow-wrap:anywhere} h1,h2{line-height:1.25} p{line-height:1.55}
figure{margin:12px 0} img{display:block;max-width:100%;max-height:380px;object-fit:contain}
figcaption{font-size:.85rem;color:#3e5551} dl{display:grid;grid-template-columns:auto 1fr;gap:4px 14px}
dd{margin:0} .action{white-space:pre-wrap} .meta{color:#3e5551} li{margin:.35em 0}
@media print{body{padding:0;background:white}article{break-inside:avoid}}
</style><title>图文分镜交付单</title></head><body>"#;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    pub work_id: String,
    pub document_id: String,
    pub board_id: String,
    pub board_revision: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preview {
    pub title: String,
    pub cards: usize,
    pub images: usize,
    pub missing: Vec<Missing>,
    pub file_name: Option<String>,
    pub seal: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Missing {
    pub card: usize,
    pub title: String,
    pub message: &'static str,
}

pub(crate) struct Rendered {
    pub preview: Preview,
    html: String,
}

fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn timecode(time: Option<u128>) -> String {
    time.map_or_else(
        || "待定".into(),
        |m| {
            format!(
                "{:02}:{:02}:{:02}.{:03}",
                m / 3600000,
                m / 60000 % 60,
                m / 1000 % 60,
                m % 1000
            )
        },
    )
}

fn missing_reason(code: &str) -> &'static str {
    match code {
        "ASSET_FILE_MISSING" => "固定版本的文件缺失。",
        "ASSET_FILE_CHANGED" => "固定版本的文件内容已变化。",
        "ASSET_PREVIEW_UNSUPPORTED" => "固定版本的图片格式或尺寸无法校验。",
        "BOARD_HANDOFF_IMAGE_ORIENTATION" => {
            "图片带有旋转方向或无法确认朝向。请将正确朝向烘焙到图像后登记新版本。"
        }
        "BOARD_HANDOFF_IMAGE_PROFILE" => {
            "图片带有嵌入 ICC 色彩配置。请在本地转换为 sRGB 并登记新版本。"
        }
        _ => "固定版本不可用或未通过核验。",
    }
}

pub(crate) fn render(
    db: &Connection,
    project: &str,
    request: &Request,
    mut read_image: impl FnMut(&Connection, &str, &str) -> Result<asset_library::Preview, String>,
) -> Result<Rendered, String> {
    if request.project_id != project
        || !ids::valid_id(&request.document_id)
        || !ids::valid_id(&request.board_id)
        || !ids::valid_id(&request.work_id)
        || request.board_revision < 0
    {
        return Err(INVALID.into());
    }
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let active: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM documents WHERE id=?1 AND work_id=?2 AND deleted_at IS NULL AND status<>'archived')",
        params![request.document_id,request.work_id], |row| row.get(0)).map_err(sql_error)?;
    if !active {
        return Err(SCOPE.into());
    }
    let graph = store::load(&tx, project, &request.work_id)?;
    if graph.revision != request.board_revision {
        return Err("REVISION_CONFLICT".into());
    }
    let board = graph
        .boards
        .iter()
        .find(|b| b.id == request.board_id && b.board_type == "storyboard")
        .ok_or(SCOPE)?;
    if board.cards.is_empty() || !board.cards.iter().any(|card| card.display.kind == "shot") {
        return Err(INVALID.into());
    }
    if board.cards.len() > MAX_CARDS {
        return Err(LIMIT.into());
    }
    let (work_title, shot_revision, production) =
        shots::board_handoff(&tx, project, &request.work_id, &board.id)?;
    let scenes: HashMap<_, _> = graph
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node.title.as_str()))
        .collect();
    let mut html = String::from(PAGE);
    write!(html, "<header><p class=\"meta\">影视制作 · 图文分镜交付单</p><h1>{}</h1><p>{}</p><p class=\"meta\">按已保存的分镜板顺序 · {} 张卡片</p></header><main>",
        escape(&board.title), escape(&work_title), board.cards.len()).map_err(|_|INVALID)?;
    let mut cache = HashMap::new();
    let mut missing = Vec::new();
    let mut images = 0;
    for (index, card) in board.cards.iter().enumerate() {
        let number = index + 1;
        let is_shot = card.display.kind == "shot";
        write!(
            html,
            "<article><h2>{number:03} · {}{}</h2>",
            escape(&card.display.title),
            if is_shot { "" } else { " · 笔记" }
        )
        .map_err(|_| INVALID)?;
        if let (Some(asset), Some(version)) = (&card.asset_id, &card.version_id) {
            let cached = cache
                .entry((asset, version))
                .or_insert_with(|| read_image(&tx, asset, version));
            match cached {
                Ok(raster) => {
                    let (mime, encoded) = raster.raster_for_handoff();
                    let item = graph
                        .assets
                        .iter()
                        .find(|item| item.asset_id == *asset && item.version_id == *version);
                    if !matches!(
                        mime,
                        "image/png" | "image/jpeg" | "image/gif" | "image/webp"
                    ) || item.is_none()
                    {
                        missing.push(Missing {
                            card: number,
                            title: card.display.title.clone(),
                            message: "固定版本无法核对。",
                        });
                    } else {
                        if encoded.len() > MAX_RENDER_BYTES.saturating_sub(html.len()) {
                            return Err(LIMIT.into());
                        }
                        let item = item.ok_or(INVALID)?;
                        write!(html,"<figure><img src=\"data:{mime};base64,{encoded}\" alt=\"{}\"><figcaption>固定图片 · {} · v{}</figcaption></figure>",
                            escape(&card.display.title),escape(&item.title),item.version).map_err(|_|INVALID)?;
                        images += 1;
                    }
                }
                Err(code) => missing.push(Missing {
                    card: number,
                    title: card.display.title.clone(),
                    message: missing_reason(code),
                }),
            }
        } else if is_shot {
            missing.push(Missing {
                card: number,
                title: card.display.title.clone(),
                message: "分镜尚未绑定图片。",
            });
        }
        if !card.display.description.is_empty() {
            write!(
                html,
                "<h3>{}</h3><p class=\"action\">{}</p>",
                if is_shot { "分镜动作" } else { "说明" },
                escape(&card.display.description)
            )
            .map_err(|_| INVALID)?;
        }
        if is_shot {
            let scene = card.node_id.as_deref().map_or("未关联", |id| {
                scenes.get(id).copied().unwrap_or("原场景或节点已停用")
            });
            write!(
                html,
                "<dl><dt>分镜关联的场景或节点</dt><dd>{}</dd></dl>",
                escape(scene)
            )
            .map_err(|_| INVALID)?;
            if let Some(entries) = production.get(&card.id) {
                html.push_str("<h3>制作镜头</h3><ul>");
                for entry in entries {
                    write!(
                        html,
                        "<li>镜号 {:03} · {} · 时码 {} → {} · 制作场景或节点 {}",
                        entry.order,
                        escape(&entry.title),
                        timecode(entry.start),
                        timecode(entry.end),
                        escape(entry.node.as_deref().map_or("未关联", |id| {
                            scenes.get(id).copied().unwrap_or("原场景或节点已停用")
                        }))
                    )
                    .map_err(|_| INVALID)?;
                    if !entry.action.is_empty() {
                        write!(
                            html,
                            "<p class=\"action\">镜头动作 · {}</p>",
                            escape(&entry.action)
                        )
                        .map_err(|_| INVALID)?;
                    }
                    html.push_str("</li>");
                }
                html.push_str("</ul>");
            } else {
                html.push_str("<p>制作镜头未关联 · 时码待定</p>");
            }
        }
        html.push_str("</article>");
        if html.len() > MAX_RENDER_BYTES {
            return Err(LIMIT.into());
        }
    }
    html.push_str("</main></body></html>");
    let allowed = missing.is_empty();
    let seal = if allowed {
        let mut hash = Sha256::new();
        hash.update(b"vss.board-handoff.html.v1\0");
        hash.update(serde_json::to_vec(&(request, shot_revision)).map_err(|_| INVALID)?);
        hash.update(html.as_bytes());
        Some(format!("{:x}", hash.finalize()))
    } else {
        None
    };
    let file_name = seal
        .as_ref()
        .map(|value| format!("storyboard-{}.html", &value[..20]));
    let preview = Preview {
        title: board.title.clone(),
        cards: board.cards.len(),
        images,
        missing,
        file_name,
        seal,
    };
    tx.commit().map_err(sql_error)?;
    Ok(Rendered { preview, html })
}

impl Rendered {
    pub(crate) fn into_publication(self, seal: &str) -> Result<(String, Vec<u8>), String> {
        if !self.preview.missing.is_empty() {
            return Err(MISSING.into());
        }
        if self.preview.seal.as_deref() != Some(seal) {
            return Err("REVISION_CONFLICT".into());
        }
        Ok((
            self.preview.file_name.ok_or(INVALID)?,
            self.html.into_bytes(),
        ))
    }
}

#[cfg(windows)]
impl Rendered {
    pub(crate) fn publish(
        self,
        folder: &crate::folder::FolderGuard,
        seal: &str,
    ) -> Result<String, String> {
        let (name, bytes) = self.into_publication(seal)?;
        let mut payload = Some(bytes);
        crate::export::disk::publish_rendered(
            folder,
            std::slice::from_ref(&name),
            None,
            None,
            &std::sync::atomic::AtomicBool::new(false),
            |_| payload.take().ok_or_else(|| INVALID.into()),
        )
        .map_err(|_| "BOARD_HANDOFF_IO")?;
        Ok(name)
    }
}
