//! Trusted startup assets and private-controller approval. No HTTP approval exists.
use super::{
    BootstrapRequest, HttpState, RequestContext, TOKEN_LIFETIME, Token, decode_secret,
    digest_matches, error, secret_digest, unavailable,
};
use axum::{
    Json,
    body::Bytes,
    extract::{Extension, State, rejection::JsonRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{json, value::RawValue};
use std::{
    fs,
    io::{self, Read},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
const PAIR_LIFETIME: Duration = Duration::from_secs(90);
const TOKEN_CAPACITY: usize = 32;
const ASSET_LIMIT: u64 = 8 * 1024 * 1024;
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'";

pub(crate) struct Browser {
    index: Bytes,
    javascript: Bytes,
    stylesheet: Bytes,
    auth: Mutex<PairState>,
}
struct Pending {
    digest: [u8; 32],
    code: String,
    approved: bool,
    expires: Instant,
}
#[derive(Default)]
struct PairState {
    pending: Option<Pending>,
    tokens: Vec<Token>,
    used: Vec<([u8; 32], Instant)>,
}
impl Browser {
    pub(crate) fn load(dist: &Path) -> io::Result<Self> {
        check_path(dist, true)?;
        check_path(&dist.join("assets"), true)?;
        Ok(Self {
            index: asset(&dist.join("index.html"))?,
            javascript: asset(&dist.join("assets/app.js"))?,
            stylesheet: asset(&dist.join("assets/app.css"))?,
            auth: Mutex::new(PairState::default()),
        })
    }
    pub(crate) fn approve(&self, code: &str) -> bool {
        if code.len() != 8
            || !code
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b))
        {
            return false;
        }
        let Ok(mut state) = self.auth.lock() else {
            return false;
        };
        let now = Instant::now();
        state.approve(code, now)
    }
    pub(super) fn accepts(&self, candidate: &[u8; 32], now: Instant) -> bool {
        let Ok(mut state) = self.auth.lock() else {
            return false;
        };
        state.tokens.retain(|token| now < token.expires_at);
        let digest = secret_digest(candidate);
        state
            .tokens
            .iter()
            .any(|token| digest_matches(&token.digest, &digest))
    }
}
fn check_path(path: &Path, directory: bool) -> io::Result<()> {
    // Check every existing ancestor: a trusted lexical dist cannot hide a junction.
    for ancestor in path.ancestors() {
        let metadata = fs::symlink_metadata(ancestor)?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                return Err(io::Error::other("asset path rejected"));
            }
        }
        if metadata.file_type().is_symlink() {
            return Err(io::Error::other("asset path rejected"));
        }
    }
    let metadata = fs::symlink_metadata(path)?;
    if (directory && !metadata.is_dir()) || (!directory && !metadata.is_file()) {
        return Err(io::Error::other("asset path rejected"));
    }
    Ok(())
}
fn asset(path: &Path) -> io::Result<Bytes> {
    check_path(path, false)?;
    let file = fs::File::open(path)?;
    if !file.metadata()?.is_file() || file.metadata()?.len() > ASSET_LIMIT {
        return Err(io::Error::other("asset size rejected"));
    }
    let mut bytes = Vec::new();
    file.take(ASSET_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > ASSET_LIMIT {
        return Err(io::Error::other("asset size rejected"));
    }
    Ok(Bytes::from(bytes))
}
impl PairState {
    fn request(
        &mut self,
        nonce: &[u8; 32],
        code: String,
        now: Instant,
    ) -> Result<String, StatusCode> {
        self.tokens.retain(|token| now < token.expires_at);
        self.used.retain(|(_, expiry)| now < *expiry);
        if self
            .used
            .iter()
            .any(|(digest, _)| digest_matches(digest, &secret_digest(nonce)))
        {
            return Err(StatusCode::GONE);
        }
        if let Some(pending) = self
            .pending
            .as_ref()
            .filter(|pending| now < pending.expires)
        {
            if !digest_matches(&pending.digest, &secret_digest(nonce)) {
                return Err(StatusCode::CONFLICT);
            }
            return Ok(pending.code.clone());
        }
        if self.tokens.len() >= TOKEN_CAPACITY {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        self.pending = Some(Pending {
            digest: secret_digest(nonce),
            code: code.clone(),
            approved: false,
            expires: now + PAIR_LIFETIME,
        });
        Ok(code)
    }
    fn approve(&mut self, code: &str, now: Instant) -> bool {
        let Some(pending) = self.pending.as_mut() else {
            return false;
        };
        if now >= pending.expires || pending.code != code {
            return false;
        }
        pending.approved = true;
        true
    }
    fn claim(&mut self, nonce: &[u8; 32], digest: [u8; 32], now: Instant) -> StatusCode {
        let Some(pending) = self.pending.as_mut() else {
            return StatusCode::GONE;
        };
        if now >= pending.expires || !digest_matches(&pending.digest, &secret_digest(nonce)) {
            return StatusCode::GONE;
        }
        if !pending.approved {
            return StatusCode::ACCEPTED;
        }
        self.tokens.retain(|token| now < token.expires_at);
        if self.tokens.len() >= TOKEN_CAPACITY {
            return StatusCode::TOO_MANY_REQUESTS;
        }
        self.used.push((pending.digest, now + TOKEN_LIFETIME));
        self.pending = None;
        self.tokens.push(Token {
            digest,
            expires_at: now + TOKEN_LIFETIME,
        });
        StatusCode::OK
    }
}
fn parse_object(raw: &str) -> Result<BootstrapRequest, StatusCode> {
    if !raw.trim_start().starts_with('{') {
        return Err(StatusCode::BAD_REQUEST);
    }
    serde_json::from_str(raw).map_err(|_| StatusCode::BAD_REQUEST)
}

fn parse(body: Result<Json<Box<RawValue>>, JsonRejection>) -> Result<[u8; 32], StatusCode> {
    let body = body
        .map_err(|rejection| {
            if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
                StatusCode::PAYLOAD_TOO_LARGE
            } else {
                StatusCode::BAD_REQUEST
            }
        })?
        .0;
    let body = parse_object(body.get())?;
    if !body
        .nonce
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    decode_secret(&body.nonce).ok_or(StatusCode::BAD_REQUEST)
}
pub(super) async fn request(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    body: Result<Json<Box<RawValue>>, JsonRejection>,
) -> Response {
    let Some(browser) = state.browser.as_ref() else {
        return error(StatusCode::NOT_FOUND, "NOT_FOUND", &context.request_id);
    };
    let nonce = match parse(body) {
        Ok(nonce) => nonce,
        Err(status) => return error(status, "INVALID_REQUEST", &context.request_id),
    };
    let mut random = [0u8; 4];
    if getrandom::fill(&mut random).is_err() {
        return unavailable(&context);
    }
    let Ok(mut auth) = browser.auth.lock() else {
        return unavailable(&context);
    };
    let now = Instant::now();
    match auth.request(&nonce, hex::encode_upper(random), now) {
        Ok(code) => Json(json!({"data":{"code":code}})).into_response(),
        Err(status) => error(status, "PAIRING_UNAVAILABLE", &context.request_id),
    }
}
pub(super) async fn claim(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    body: Result<Json<Box<RawValue>>, JsonRejection>,
) -> Response {
    let Some(browser) = state.browser.as_ref() else {
        return error(StatusCode::NOT_FOUND, "NOT_FOUND", &context.request_id);
    };
    let nonce = match parse(body) {
        Ok(nonce) => nonce,
        Err(status) => return error(status, "INVALID_REQUEST", &context.request_id),
    };
    let mut token = [0u8; 32];
    if getrandom::fill(&mut token).is_err() {
        return unavailable(&context);
    }
    let Ok(mut auth) = browser.auth.lock() else {
        return unavailable(&context);
    };
    let now = Instant::now();
    let status = auth.claim(&nonce, secret_digest(&token), now);
    let response = if status == StatusCode::OK {
        Json(json!({"data":{"token":hex::encode(token)}})).into_response()
    } else if status == StatusCode::ACCEPTED {
        (status, Json(json!({"data":{"pending":true}}))).into_response()
    } else {
        error(status, "PAIRING_UNAVAILABLE", &context.request_id)
    };
    token.fill(0);
    response
}
enum Asset {
    Index,
    Javascript,
    Stylesheet,
}

fn serve(state: &HttpState, context: &RequestContext, which: Asset) -> Response {
    let Some(browser) = state.browser.as_ref() else {
        return error(StatusCode::NOT_FOUND, "NOT_FOUND", &context.request_id);
    };
    let (bytes, media) = match which {
        Asset::Index => (&browser.index, "text/html; charset=utf-8"),
        Asset::Javascript => (&browser.javascript, "text/javascript; charset=utf-8"),
        Asset::Stylesheet => (&browser.stylesheet, "text/css; charset=utf-8"),
    };
    (
        [
            (header::CONTENT_TYPE, media),
            (header::CONTENT_SECURITY_POLICY, CSP),
        ],
        bytes.clone(),
    )
        .into_response()
}
pub(super) async fn index(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
) -> Response {
    serve(&state, &context, Asset::Index)
}
pub(super) async fn javascript(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
) -> Response {
    serve(&state, &context, Asset::Javascript)
}
pub(super) async fn stylesheet(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
) -> Response {
    serve(&state, &context, Asset::Stylesheet)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pairing_is_idempotent_exclusive_and_requires_private_approval() {
        let now = Instant::now();
        let mut state = PairState::default();
        let nonce = [1; 32];
        assert_eq!(
            state.request(&nonce, "1234ABCD".into(), now).unwrap(),
            "1234ABCD"
        );
        assert_eq!(
            state
                .request(&nonce, "FFFFFFFF".into(), now + Duration::from_secs(20))
                .unwrap(),
            "1234ABCD"
        );
        assert_eq!(state.pending.as_ref().unwrap().expires, now + PAIR_LIFETIME);
        assert_eq!(
            state.request(&[2; 32], "00000000".into(), now),
            Err(StatusCode::CONFLICT)
        );
        assert_eq!(state.claim(&nonce, [3; 32], now), StatusCode::ACCEPTED);
        assert!(!state.approve("00000000", now));
        assert!(state.approve("1234ABCD", now));
        assert_eq!(state.claim(&[2; 32], [3; 32], now), StatusCode::GONE);
        assert_eq!(state.claim(&nonce, [3; 32], now), StatusCode::OK);
        assert!(state.pending.is_none());
        assert_eq!(state.claim(&nonce, [3; 32], now), StatusCode::GONE);
        assert_eq!(
            state.request(&nonce, "1234ABCD".into(), now),
            Err(StatusCode::GONE)
        );
        assert!(state.request(&[2; 32], "22222222".into(), now).is_ok());
        assert_eq!(state.tokens.len(), 1);
    }
    #[test]
    fn exact_pair_deadline_and_capacity_do_not_evict_active_tabs() {
        let now = Instant::now();
        let mut state = PairState::default();
        state.request(&[1; 32], "1234ABCD".into(), now).unwrap();
        assert!(!state.approve("1234ABCD", now + PAIR_LIFETIME));
        assert_eq!(
            state.claim(&[1; 32], [2; 32], now + PAIR_LIFETIME),
            StatusCode::GONE
        );
        for index in 0..TOKEN_CAPACITY {
            let nonce = [index as u8; 32];
            state
                .request(&nonce, "1234ABCD".into(), now + PAIR_LIFETIME)
                .unwrap();
            assert!(state.approve("1234ABCD", now + PAIR_LIFETIME));
            assert_eq!(
                state.claim(&nonce, secret_digest(&nonce), now + PAIR_LIFETIME),
                StatusCode::OK
            );
        }
        assert_eq!(
            state.request(&[200; 32], "1234ABCD".into(), now + PAIR_LIFETIME),
            Err(StatusCode::TOO_MANY_REQUESTS)
        );
        assert_eq!(state.tokens.len(), TOKEN_CAPACITY);
        assert!(
            state
                .request(
                    &[200; 32],
                    "1234ABCD".into(),
                    now + PAIR_LIFETIME + TOKEN_LIFETIME
                )
                .is_ok()
        );
    }
    #[test]
    fn pairing_nonce_is_canonical_and_schema_is_closed() {
        fn body(raw: &str) -> Result<Json<Box<RawValue>>, JsonRejection> {
            Ok(Json(serde_json::from_str(raw).unwrap()))
        }
        let canonical = format!(r#"{{"nonce":"{}"}}"#, "ab".repeat(32));
        assert!(parse(body(&canonical)).is_ok());
        for nonce in ["AB".repeat(32), "ab".repeat(31), "zz".repeat(32)] {
            let raw = format!(r#"{{"nonce":"{nonce}"}}"#);
            assert!(parse(body(&raw)).is_err());
        }
        for raw in [
            format!(r#"["{}"]"#, "ab".repeat(32)),
            format!(
                r#"{{"nonce":"{}","nonce":"{}"}}"#,
                "ab".repeat(32),
                "ab".repeat(32)
            ),
            format!(r#"{{"nonce":"{}","approved":true}}"#, "ab".repeat(32)),
            "null".into(),
            "{}".into(),
        ] {
            assert!(parse(body(&raw)).is_err());
        }
    }
    #[test]
    fn browser_tokens_are_short_lived_and_separate_from_native_readiness() {
        let now = Instant::now();
        let browser = Browser {
            index: Bytes::new(),
            javascript: Bytes::new(),
            stylesheet: Bytes::new(),
            auth: Mutex::new(PairState::default()),
        };
        let mut native = super::super::AuthState::new(&[9; 32], now);
        let nonce = [1; 32];
        let token = [2; 32];
        {
            let mut state = browser.auth.lock().unwrap();
            state.request(&nonce, "1234ABCD".into(), now).unwrap();
            assert!(state.approve("1234ABCD", now));
            assert_eq!(
                state.claim(&nonce, secret_digest(&token), now),
                StatusCode::OK
            );
        }
        assert!(browser.accepts(&token, now));
        assert!(!native.accepts(&token, now));
        assert!(native.exchange(&[9; 32], secret_digest(&[3; 32]), now));
        assert!(!browser.accepts(&[3; 32], now));
        assert!(!browser.accepts(&token, now + TOKEN_LIFETIME));
        assert!(browser.auth.lock().unwrap().tokens.is_empty());
    }
}
