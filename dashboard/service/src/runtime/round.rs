//! Local operator round command. The trusted invocation carries its scope over stdin.
use std::path::Path;

use super::{open_collection_store, windows};
use crate::{
    Environment,
    reports::{self, Binding, Create, Finalize},
};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoundRequest {
    pub binding: Binding,
    pub action: RoundAction,
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum RoundAction {
    Create {
        key: String,
        request: Create,
    },
    Finalize {
        key: String,
        session_id: String,
        request: Finalize,
    },
    ImportBridge {
        session_id: String,
        package_json: String,
    },
    Read {
        session_id: String,
        revision: Option<u32>,
    },
}

pub async fn report_round(
    env: Environment,
    request: RoundRequest,
) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
    report_round_in(&windows::local_app_data()?, env, request).await
}
pub(super) async fn report_round_in(
    base: &Path,
    env: Environment,
    request: RoundRequest,
) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
    let (_root, mut store) = open_collection_store(base, env).await?;
    let b = &request.binding;
    let result = match request.action {
        RoundAction::Create { key, request } => reports::create(&mut store, b, &key, &request)
            .await
            .map(serde_json::to_value),
        RoundAction::Finalize {
            key,
            session_id,
            request,
        } => reports::finalize(&mut store, b, &session_id, &key, &request)
            .await
            .map(serde_json::to_value),
        RoundAction::ImportBridge {
            session_id,
            package_json,
        } => reports::import_bridge(&mut store, b, &session_id, package_json.as_bytes())
            .await
            .map(serde_json::to_value),
        RoundAction::Read {
            session_id,
            revision,
        } => reports::operator_report(&mut store, b, &session_id, revision)
            .await
            .map(serde_json::to_value),
    };
    store.close().await?;
    Ok(result??)
}
