use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::core::w;

use super::SyncIssue;
use super::remote::{HttpReply, ReadTransport};

const DEADLINE: Duration = Duration::from_secs(15);
const PHASE_TIMEOUT_MS: i32 = 5_000;
const MAX_HEADERS: usize = 32 * 1024;
const MAX_BODY: usize = 2 * 1024 * 1024;
const READ_SIZE: usize = 8 * 1024;

pub(crate) struct GitHubHttps {
    token: Option<String>,
}

impl GitHubHttps {
    pub(crate) fn new(token: Option<String>) -> Result<Self, SyncIssue> {
        if token.as_deref().is_some_and(|value| {
            value.is_empty()
                || value.len() > 512
                || !value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        }) {
            return Err(SyncIssue::Protocol);
        }
        Ok(Self { token })
    }
}

impl ReadTransport for GitHubHttps {
    fn get(&mut self, path: &str) -> Result<HttpReply, SyncIssue> {
        if !allowed_path(path) {
            return Err(SyncIssue::Protocol);
        }
        let deadline = Instant::now() + DEADLINE;
        let native = NativeRequest::open(path, self.token.as_deref())?;
        native.read(deadline)
    }
}

fn allowed_path(path: &str) -> bool {
    if path.len() > 1024 {
        return false;
    }
    let Some(path) = path.strip_prefix("/repos/") else {
        return false;
    };
    let mut parts = path.splitn(3, '/');
    let (Some(owner), Some(repo), Some(endpoint)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if owner.is_empty()
        || owner.len() > 39
        || !owner
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        || repo.is_empty()
        || matches!(repo, "." | "..")
        || !repo
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    {
        return false;
    }
    if let Some(number) = endpoint.strip_prefix("pulls/") {
        return !number.starts_with('0')
            && number.bytes().all(|byte| byte.is_ascii_digit())
            && number.parse::<u64>().is_ok();
    }
    if let Some(branch) = endpoint.strip_prefix("rules/branches/") {
        return valid_branch(branch);
    }
    let Some((sha, page)) = endpoint
        .strip_prefix("commits/")
        .and_then(|value| value.split_once("/check-runs?filter=all&per_page=100&page="))
    else {
        return false;
    };
    sha.len() == 40
        && sha.bytes().all(|byte| byte.is_ascii_hexdigit())
        && matches!(page, "1" | "2" | "3" | "4")
}

fn valid_branch(branch: &str) -> bool {
    let mut remaining = branch.as_bytes();
    let mut decoded = Vec::with_capacity(remaining.len());
    while let Some((&byte, rest)) = remaining.split_first() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            decoded.push(byte);
            remaining = rest;
        } else if let [b'%', high, low, rest @ ..] = remaining {
            let Some(high) = hex_value(*high) else {
                return false;
            };
            let Some(low) = hex_value(*low) else {
                return false;
            };
            let value = (high << 4) | low;
            // Refuse escapes whose decoded byte could alter the path or the request.
            if value.is_ascii() && value != b'/' {
                return false;
            }
            decoded.push(value);
            remaining = rest;
        } else {
            return false;
        }
    }
    std::str::from_utf8(&decoded).is_ok()
        && decoded
            .split(|byte| *byte == b'/')
            .all(|part| !part.is_empty() && !matches!(part, b"." | b".."))
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

struct Handle(*mut c_void);

impl Handle {
    fn new(value: *mut c_void) -> Result<Self, SyncIssue> {
        if value.is_null() {
            return Err(last_error());
        }
        Ok(Self(value))
    }

    fn option<T>(&self, option: u32, value: &T) -> Result<(), SyncIssue> {
        checked(unsafe {
            WinHttpSetOption(
                self.0,
                option,
                std::ptr::from_ref(value).cast(),
                size_of::<T>() as u32,
            )
        })
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

struct NativeRequest {
    // Rust drops the request before its parent handles.
    request: Handle,
    _connection: Handle,
    _session: Handle,
}

impl NativeRequest {
    fn open(path: &str, token: Option<&str>) -> Result<Self, SyncIssue> {
        let session = Handle::new(unsafe {
            WinHttpOpen(
                w!("VisualStoryStudio-Dashboard"),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                null(),
                null(),
                WINHTTP_FLAG_SECURE_DEFAULTS,
            )
        })?;
        checked(unsafe {
            WinHttpSetTimeouts(
                session.0,
                PHASE_TIMEOUT_MS,
                PHASE_TIMEOUT_MS,
                PHASE_TIMEOUT_MS,
                PHASE_TIMEOUT_MS,
            )
        })?;
        session.option(
            WINHTTP_OPTION_MAX_RESPONSE_HEADER_SIZE,
            &(MAX_HEADERS as u32),
        )?;
        let connection =
            Handle::new(unsafe { WinHttpConnect(session.0, w!("api.github.com"), 443, 0) })?;
        let target: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let request = Handle::new(unsafe {
            WinHttpOpenRequest(
                connection.0,
                w!("GET"),
                target.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE,
            )
        })?;
        request.option(
            WINHTTP_OPTION_DISABLE_FEATURE,
            &(WINHTTP_DISABLE_REDIRECTS
                | WINHTTP_DISABLE_COOKIES
                | WINHTTP_DISABLE_AUTHENTICATION
                | WINHTTP_DISABLE_KEEP_ALIVE),
        )?;
        request.option(
            WINHTTP_OPTION_AUTOLOGON_POLICY,
            &WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
        )?;
        let mut headers: Vec<u16> =
            "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n"
                .encode_utf16()
                .collect();
        if let Some(token) = token {
            headers.extend("Authorization: Bearer ".encode_utf16());
            headers.extend(token.encode_utf16());
            headers.extend([13, 10]);
        }
        checked(unsafe {
            WinHttpAddRequestHeaders(
                request.0,
                headers.as_ptr(),
                headers.len() as u32,
                WINHTTP_ADDREQ_FLAG_ADD,
            )
        })?;
        Ok(Self {
            request,
            _connection: connection,
            _session: session,
        })
    }

    fn read(self, deadline: Instant) -> Result<HttpReply, SyncIssue> {
        let handle = self.request.0;
        let (sender, receiver) = mpsc::channel();
        let context = Arc::new(CallbackState {
            sender,
            buffer: UnsafeCell::new([0; READ_SIZE]),
        });
        let native_context = Arc::into_raw(Arc::clone(&context)) as usize;
        // Pass a nonzero context before any operation so HANDLE_CLOSING can release
        // the native reference even when SendRequest fails immediately.
        if let Err(issue) = self.register_callback(native_context) {
            unsafe { drop(Arc::from_raw(native_context as *const CallbackState)) };
            return Err(issue);
        }
        remaining(deadline)?;
        checked(unsafe { WinHttpSendRequest(handle, null(), 0, null(), 0, 0, native_context) })?;
        if wait(&receiver, deadline)? != Completion::Sent {
            return Err(SyncIssue::Protocol);
        }
        checked(unsafe { WinHttpReceiveResponse(handle, null_mut()) })?;
        if wait(&receiver, deadline)? != Completion::Headers {
            return Err(SyncIssue::Protocol);
        }
        let status = self.status()?;
        let mut reply = self.headers(status)?;
        loop {
            remaining(deadline)?;
            checked(unsafe {
                WinHttpReadData(
                    handle,
                    context.buffer.get().cast(),
                    READ_SIZE as u32,
                    null_mut(),
                )
            })?;
            let Completion::Read(size) = wait(&receiver, deadline)? else {
                return Err(SyncIssue::Protocol);
            };
            if size == 0 {
                return Ok(reply);
            }
            if size > READ_SIZE || size > MAX_BODY - reply.body.len() {
                return Err(SyncIssue::Incomplete);
            }
            // READ_COMPLETE is sent after the native write to this buffer. The
            // next native read starts only after this copy returns.
            let buffer = unsafe { &*context.buffer.get() };
            reply.body.extend_from_slice(&buffer[..size]);
        }
    }

    fn register_callback(&self, context: usize) -> Result<(), SyncIssue> {
        self.request
            .option(WINHTTP_OPTION_CONTEXT_VALUE, &context)?;
        let previous = unsafe {
            WinHttpSetStatusCallback(
                self.request.0,
                Some(callback),
                WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING
                    | WINHTTP_CALLBACK_FLAG_SENDREQUEST_COMPLETE
                    | WINHTTP_CALLBACK_FLAG_HEADERS_AVAILABLE
                    | WINHTTP_CALLBACK_FLAG_READ_COMPLETE
                    | WINHTTP_CALLBACK_FLAG_REQUEST_ERROR,
                0,
            )
        };
        if previous.is_some_and(|value| value as usize == usize::MAX) {
            return Err(last_error());
        }
        Ok(())
    }

    fn status(&self) -> Result<u16, SyncIssue> {
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        checked(unsafe {
            WinHttpQueryHeaders(
                self.request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                std::ptr::from_mut(&mut status).cast(),
                &mut size,
                null_mut(),
            )
        })?;
        if !(100..=599).contains(&status) {
            return Err(SyncIssue::Protocol);
        }
        Ok(status as u16)
    }

    fn headers(&self, status: u16) -> Result<HttpReply, SyncIssue> {
        // WinHTTP limits the wire headers. The query buffer accommodates their
        // UTF-16 representation and rejects any larger native result.
        let mut raw = vec![0u16; MAX_HEADERS + 1];
        let mut bytes = (raw.len() * size_of::<u16>()) as u32;
        checked(unsafe {
            WinHttpQueryHeaders(
                self.request.0,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                null(),
                raw.as_mut_ptr().cast(),
                &mut bytes,
                null_mut(),
            )
        })?;
        let units = bytes as usize / size_of::<u16>();
        if units > raw.len() || !bytes.is_multiple_of(2) {
            return Err(SyncIssue::Incomplete);
        }
        let raw = String::from_utf16(&raw[..units]).map_err(|_| SyncIssue::Protocol)?;
        parse_headers(status, raw.trim_end_matches('\0'))
    }
}

fn parse_headers(status: u16, raw: &str) -> Result<HttpReply, SyncIssue> {
    let mut reply = HttpReply {
        status,
        body: Vec::new(),
        link: None,
        retry_after: None,
        rate_remaining: None,
        rate_reset: None,
    };
    for line in raw.split("\r\n").skip(1).filter(|line| !line.is_empty()) {
        let (name, value) = line.split_once(':').ok_or(SyncIssue::Protocol)?;
        let field = match name.to_ascii_lowercase().as_str() {
            "link" => &mut reply.link,
            "retry-after" => &mut reply.retry_after,
            "x-ratelimit-remaining" => &mut reply.rate_remaining,
            "x-ratelimit-reset" => &mut reply.rate_reset,
            _ => continue,
        };
        if field.is_some() || value.len() > 4096 || value.contains(['\r', '\n', '\0']) {
            return Err(SyncIssue::Protocol);
        }
        *field = Some(value.trim().to_owned());
    }
    Ok(reply)
}

struct CallbackState {
    sender: mpsc::Sender<Result<Completion, SyncIssue>>,
    buffer: UnsafeCell<[u8; READ_SIZE]>,
}

// The caller starts one native read at a time and copies only after its
// completion callback. The native Arc keeps the buffer alive after cancellation.
unsafe impl Sync for CallbackState {}

#[derive(PartialEq, Eq)]
enum Completion {
    Sent,
    Headers,
    Read(usize),
}

unsafe extern "system" fn callback(
    _: *mut c_void,
    context: usize,
    status: u32,
    info: *mut c_void,
    length: u32,
) {
    if context == 0 {
        return;
    }
    let context = context as *const CallbackState;
    if status == WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING {
        // WinHTTP guarantees this is the final notification on the handle.
        unsafe { drop(Arc::from_raw(context)) };
        return;
    }
    // The receiver can start closing the handle as soon as it gets this
    // notification. Keep the callback state alive through the send.
    let state = unsafe {
        Arc::increment_strong_count(context);
        Arc::from_raw(context)
    };
    let result = match status {
        WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE => Ok(Completion::Sent),
        WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE => Ok(Completion::Headers),
        WINHTTP_CALLBACK_STATUS_READ_COMPLETE => Ok(Completion::Read(length as usize)),
        WINHTTP_CALLBACK_STATUS_REQUEST_ERROR
            if length as usize >= size_of::<WINHTTP_ASYNC_RESULT>() && !info.is_null() =>
        {
            let error = unsafe { info.cast::<WINHTTP_ASYNC_RESULT>().read_unaligned().dwError };
            Err(network_error(error))
        }
        _ => Err(SyncIssue::Protocol),
    };
    let _ = state.sender.send(result);
}

fn wait(
    receiver: &mpsc::Receiver<Result<Completion, SyncIssue>>,
    deadline: Instant,
) -> Result<Completion, SyncIssue> {
    let result = receiver
        .recv_timeout(remaining(deadline)?)
        .map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => SyncIssue::Offline,
            mpsc::RecvTimeoutError::Disconnected => SyncIssue::Protocol,
        })?;
    remaining(deadline)?;
    result
}

fn remaining(deadline: Instant) -> Result<Duration, SyncIssue> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(SyncIssue::Offline);
    }
    Ok(remaining)
}

fn checked(result: i32) -> Result<(), SyncIssue> {
    if result == 0 {
        return Err(last_error());
    }
    Ok(())
}

fn last_error() -> SyncIssue {
    network_error(unsafe { GetLastError() })
}

fn network_error(error: u32) -> SyncIssue {
    match error {
        ERROR_WINHTTP_TIMEOUT
        | ERROR_WINHTTP_CANNOT_CONNECT
        | ERROR_WINHTTP_NAME_NOT_RESOLVED
        | ERROR_WINHTTP_CONNECTION_ERROR
        | ERROR_WINHTTP_OPERATION_CANCELLED => SyncIssue::Offline,
        ERROR_WINHTTP_HEADER_COUNT_EXCEEDED
        | ERROR_WINHTTP_HEADER_SIZE_OVERFLOW
        | ERROR_WINHTTP_CHUNKED_ENCODING_HEADER_SIZE_OVERFLOW
        | ERROR_WINHTTP_RESPONSE_DRAIN_OVERFLOW => SyncIssue::Incomplete,
        _ => SyncIssue::Protocol,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_supported_get_paths_are_accepted() {
        let sha = "a".repeat(40);
        for path in [
            "/repos/synthetic/repo/pulls/1",
            "/repos/synthetic/repo/rules/branches/feature%2F%E6%B5%8B%E8%AF%95",
            &format!(
                "/repos/synthetic/repo/commits/{sha}/check-runs?filter=all&per_page=100&page=4"
            ),
        ] {
            assert!(allowed_path(path), "{path}");
        }
        for path in [
            "https://api.github.com/repos/synthetic/repo/pulls/1",
            "//api.github.com/repos/synthetic/repo/pulls/1",
            "/repos/synthetic/../pulls/1",
            "/repos/synthetic/repo/pulls/0",
            "/repos/synthetic/repo/pulls/1?extra=1",
            "/repos/synthetic/repo/pulls/1\r\nHost: fake",
            "/repos/synthetic/repo/rules/branches/main?extra=1",
            "/repos/synthetic/repo/rules/branches/main%2F..",
            "/repos/synthetic/repo/rules/branches/main%252F..",
            "/repos/synthetic/repo/rules/branches/main%5C..",
            "/repos/synthetic/repo/rules/branches/main%0D%0A",
            "/repos/synthetic/repo/rules/branches/%C0%AF",
            &format!(
                "/repos/synthetic/repo/commits/{sha}/check-runs?filter=all&per_page=100&page=5"
            ),
            &format!(
                "/repos/synthetic/repo/commits/{sha}/check-runs?filter=all&per_page=100&page=1&extra=1"
            ),
        ] {
            assert!(!allowed_path(path), "{path:?}");
        }
    }

    #[test]
    fn header_fields_are_bounded_unambiguous_and_never_used_as_targets() {
        let response = parse_headers(
            429,
            "HTTP/1.1 429 Too Many Requests\r\nLINK: <https://example.invalid/>; rel=\"next\"\r\nRetry-After: 5\r\nX-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: 1800\r\n\r\n",
        ).unwrap();
        assert_eq!(response.status, 429);
        assert_eq!(response.retry_after.as_deref(), Some("5"));
        assert_eq!(response.rate_remaining.as_deref(), Some("0"));
        assert_eq!(response.rate_reset.as_deref(), Some("1800"));
        assert_eq!(
            response.link.as_deref(),
            Some("<https://example.invalid/>; rel=\"next\"")
        );
        assert!(parse_headers(200, "HTTP/1.1 200 OK\r\nLink: x\r\nlink: y\r\n").is_err());
        assert!(
            parse_headers(
                200,
                &format!("HTTP/1.1 200 OK\r\nLink: {}\r\n", "x".repeat(4096))
            )
            .is_err()
        );
    }

    #[test]
    fn validates_tokens_before_creating_native_handles() {
        for value in [
            "",
            "test test",
            "test\r\n",
            "test\0",
            "tést",
            &"a".repeat(513),
        ] {
            assert!(GitHubHttps::new(Some(value.into())).is_err());
        }
        assert!(GitHubHttps::new(Some("test_value123".into())).is_ok());
        assert!(GitHubHttps::new(None).is_ok());
    }

    #[test]
    fn native_open_sets_required_options_without_sending_a_request() {
        let transport = GitHubHttps::new(Some("test_value123".into())).unwrap();
        assert!(
            NativeRequest::open("/repos/synthetic/repo/pulls/1", transport.token.as_deref())
                .is_ok()
        );
    }

    #[test]
    fn closing_native_request_releases_callback_context_without_sending() {
        let native = NativeRequest::open("/repos/synthetic/repo/pulls/1", None).unwrap();
        let (sender, receiver) = mpsc::channel();
        let context = Arc::new(CallbackState {
            sender,
            buffer: UnsafeCell::new([0; READ_SIZE]),
        });
        native
            .register_callback(Arc::into_raw(context) as usize)
            .unwrap();
        drop(native);
        assert!(matches!(
            receiver.recv_timeout(Duration::from_secs(1)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }

    #[test]
    fn ready_notifications_cannot_extend_the_absolute_deadline() {
        let (sender, receiver) = mpsc::channel();
        assert!(sender.send(Ok(Completion::Read(1))).is_ok());
        assert!(matches!(
            wait(&receiver, Instant::now()),
            Err(SyncIssue::Offline)
        ));
    }
}
