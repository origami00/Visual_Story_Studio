use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_TYPE_DISK, GetDriveTypeW,
    GetFileInformationByHandle, GetFileType, GetFinalPathNameByHandleW, VOLUME_NAME_GUID,
};

use crate::store::is_uuid;

const DRIVE_FIXED: u32 = 3;
const MAX_RECEIPT_BYTES: u64 = 64 * 1024;
const MAX_LOG_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum RunKind {
    Test,
    Build,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunReceipt {
    pub schema_version: u32,
    pub run_id: String,
    pub kind: RunKind,
    pub project_id: String,
    pub worktree_id: String,
    pub source_id: String,
    pub development_session_id: String,
    pub task_uuid: String,
    pub source_sha: String,
    pub environment: String,
    pub command: Vec<String>,
    pub started_at: String,
    pub finished_at: String,
    pub exit_code: i32,
    pub log_sha256: String,
    #[serde(
        default,
        deserialize_with = "present_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub total_count: Option<i64>,
    #[serde(
        default,
        deserialize_with = "present_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub failed_count: Option<i64>,
    #[serde(
        default,
        deserialize_with = "present_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub skipped_count: Option<i64>,
}

fn present_count<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<i64>, D::Error> {
    i64::deserialize(deserializer).map(Some)
}

#[derive(Debug, Error)]
pub(crate) enum ReceiptError {
    #[error("run ID is not a canonical UUID")]
    RunId,
    #[error("run evidence is missing or unreadable")]
    Unavailable,
    #[error("run evidence path or file object is unsafe")]
    UnsafePath,
    #[error("run evidence exceeds its size limit")]
    Size,
    #[error("run receipt has an invalid schema or field value")]
    InvalidReceipt,
    #[error("run log does not match its receipt hash")]
    LogHash,
}

/// The caller selects a separate, operator-controlled inbox and verifies the run's
/// registered bindings. Untrusted inputs only supply a canonical UUID filename stem.
pub(crate) fn read_receipt(inbox: &Path, run_id: &str) -> Result<RunReceipt, ReceiptError> {
    if !is_uuid(run_id) {
        return Err(ReceiptError::RunId);
    }
    let (path, _directories) = pin_inbox(inbox)?;
    let receipt_file = open_evidence_file(&path.join(format!("{run_id}.json")))?;
    let mut bytes = Vec::new();
    bounded_reader(&receipt_file, MAX_RECEIPT_BYTES)?
        .read_to_end(&mut bytes)
        .map_err(|_| ReceiptError::Unavailable)?;
    if bytes.len() as u64 > MAX_RECEIPT_BYTES {
        return Err(ReceiptError::Size);
    }
    // Deserialize the struct directly so duplicate fields are rejected too.
    let receipt: RunReceipt =
        serde_json::from_slice(&bytes).map_err(|_| ReceiptError::InvalidReceipt)?;
    verify_receipt(&receipt, run_id)?;

    let log_file = open_evidence_file(&path.join(format!("{run_id}.log")))?;
    let mut input = bounded_reader(&log_file, MAX_LOG_BYTES)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 8192];
    loop {
        let read = input
            .read(&mut buffer)
            .map_err(|_| ReceiptError::Unavailable)?;
        if input.limit() == 0 {
            return Err(ReceiptError::Size);
        }
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    if hex::encode(hash.finalize()) != receipt.log_sha256 {
        return Err(ReceiptError::LogHash);
    }
    // Verify links again with both read handles still open.
    verify_object(&receipt_file, false)?;
    verify_object(&log_file, false)?;
    Ok(receipt)
}

fn bounded_reader(file: &File, max: u64) -> Result<io::Take<&File>, ReceiptError> {
    if file
        .metadata()
        .map_err(|_| ReceiptError::Unavailable)?
        .len()
        > max
    {
        return Err(ReceiptError::Size);
    }
    Ok(file.take(max + 1))
}

fn verify_receipt(receipt: &RunReceipt, run_id: &str) -> Result<(), ReceiptError> {
    let scope_ids = [
        &receipt.project_id,
        &receipt.worktree_id,
        &receipt.source_id,
        &receipt.development_session_id,
        &receipt.task_uuid,
    ];
    let started = utc_timestamp(&receipt.started_at).ok_or(ReceiptError::InvalidReceipt)?;
    let finished = utc_timestamp(&receipt.finished_at).ok_or(ReceiptError::InvalidReceipt)?;
    if receipt.schema_version != 1
        || receipt.run_id != run_id
        || !scope_ids.iter().all(|id| {
            !id.is_empty()
                && id.len() <= 128
                && id.trim() == *id
                && !id.chars().any(char::is_control)
        })
        || !(lower_hex(&receipt.source_sha, 40) || lower_hex(&receipt.source_sha, 64))
        || receipt.source_sha.bytes().all(|byte| byte == b'0')
        || !lower_hex(&receipt.log_sha256, 64)
        || !matches!(
            receipt.environment.as_str(),
            "development" | "staging" | "production"
        )
        || started > finished
        || !valid_command(&receipt.command)
    {
        return Err(ReceiptError::InvalidReceipt);
    }

    match (
        receipt.kind,
        receipt.total_count,
        receipt.failed_count,
        receipt.skipped_count,
    ) {
        (_, None, None, None) => Ok(()),
        (RunKind::Test, Some(total), Some(failed), Some(skipped))
            if total >= 0
                && failed >= 0
                && skipped >= 0
                && failed.checked_add(skipped).is_some_and(|sum| sum <= total)
                && (failed == 0 || receipt.exit_code != 0) =>
        {
            Ok(())
        }
        _ => Err(ReceiptError::InvalidReceipt),
    }
}

fn lower_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn utc_timestamp(value: &str) -> Option<(u64, u32)> {
    let body = value.strip_suffix('Z')?;
    let (seconds, fraction) = match body.split_once('.') {
        Some((seconds, digits))
            if !digits.is_empty()
                && digits.len() <= 9
                && digits.bytes().all(|b| b.is_ascii_digit()) =>
        {
            (
                seconds,
                digits.parse::<u32>().ok()? * 10_u32.pow(9 - digits.len() as u32),
            )
        }
        Some(_) => return None,
        None => (body, 0),
    };

    let bytes = seconds.as_bytes();
    if bytes.len() != 19
        || !bytes.iter().enumerate().all(|(index, &byte)| match index {
            4 | 7 => byte == b'-',
            10 => byte == b'T',
            13 | 16 => byte == b':',
            _ => byte.is_ascii_digit(),
        })
    {
        return None;
    }

    let year: u64 = seconds[..4].parse().ok()?;
    let month: u64 = seconds[5..7].parse().ok()?;
    let day: u64 = seconds[8..10].parse().ok()?;
    let hour: u64 = seconds[11..13].parse().ok()?;
    let minute: u64 = seconds[14..16].parse().ok()?;
    let second: u64 = seconds[17..19].parse().ok()?;
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u64::from(leap),
        _ => return None,
    };
    if year == 0 || day == 0 || day > days_in_month || hour > 23 || minute > 59 || second > 59 {
        return None;
    }

    let sortable =
        (((((year * 100 + month) * 100 + day) * 100 + hour) * 100 + minute) * 100) + second;
    Some((sortable, fraction))
}

fn valid_command(command: &[String]) -> bool {
    command.first().is_some_and(|exe| !exe.trim().is_empty())
        && command.len() <= 64
        && command.iter().all(|arg| {
            arg.len() <= 4096 && !arg.chars().any(char::is_control) && !credential_argument(arg)
        })
}

// Reject common credential-bearing options and formats. The operator must supply an
// already-sanitized argv because arbitrary positional secrets cannot be inferred.
fn credential_argument(argument: &str) -> bool {
    let normalized = argument.to_ascii_lowercase();
    let normalized = normalized.trim();
    let option = normalized.trim_start_matches(['-', '/']);
    let (key, value) = option.split_once(['=', ':']).unwrap_or((option, ""));
    let key = key.trim().replace('_', "-");
    let named_secret = key.split(['-', '.']).any(|word| {
        matches!(
            word,
            "password" | "passwd" | "token" | "secret" | "authorization" | "credentials"
        )
    }) || matches!(
        key.as_str(),
        "api-key" | "apikey" | "private-key" | "client-key"
    );
    if named_secret
        && (normalized != option || !value.is_empty() || normalized.ends_with(['=', ':']))
    {
        return true;
    }

    let prefixes = [
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "sk-proj-",
        "sk-ant-",
        "xoxb-",
        "xoxp-",
    ];
    let token = normalized
        .split(|character: char| {
            !(character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
        })
        .any(|part| prefixes.iter().any(|prefix| part.starts_with(prefix)));
    let credential_header = normalized.contains("authorization:")
        || normalized.starts_with("bearer ")
        || normalized.starts_with("basic ");
    let credential_url = normalized.split_once("://").is_some_and(|(_, rest)| {
        rest.split(['/', '?', '#'])
            .next()
            .is_some_and(|host| host.contains('@'))
            || rest.split_once('?').is_some_and(|(_, query)| {
                query.split(['&', '#']).any(|parameter| {
                    let key = parameter.split('=').next().unwrap_or_default();
                    matches!(
                        key,
                        "token"
                            | "access_token"
                            | "api_key"
                            | "apikey"
                            | "password"
                            | "secret"
                            | "sig"
                            | "signature"
                            | "x-amz-signature"
                    )
                })
            })
    });
    token || credential_header || credential_url
}

fn pin_inbox(inbox: &Path) -> Result<(PathBuf, Vec<File>), ReceiptError> {
    let mut parts = inbox.components();
    let drive = match (parts.next(), parts.next()) {
        (Some(Component::Prefix(prefix)), Some(Component::RootDir)) => match prefix.kind() {
            Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive.to_ascii_uppercase(),
            _ => return Err(ReceiptError::UnsafePath),
        },
        _ => return Err(ReceiptError::UnsafePath),
    };
    if parts.as_path().as_os_str().is_empty()
        || inbox
            .as_os_str()
            .as_encoded_bytes()
            .split(|unit| b"\\/".contains(unit))
            .any(|part| part == b"." || part == b"..")
    {
        return Err(ReceiptError::UnsafePath);
    }

    let drive_root = [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: drive_root is a NUL-terminated local-drive path.
    if unsafe { GetDriveTypeW(drive_root.as_ptr()) } != DRIVE_FIXED {
        return Err(ReceiptError::UnsafePath);
    }
    let root_path = PathBuf::from(format!(r"\\?\{}:\", char::from(drive)));
    let root = open_directory(&root_path)?;
    let mut path = final_name(&root)?;
    // Anchor subsequent opens to the volume GUID. A substituted drive root
    // resolves to a directory beneath the root and is rejected here.
    let mut root_parts = path.components();
    if !matches!(
        root_parts.next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Verbatim(name) if name.as_encoded_bytes().starts_with(b"Volume{"))
    ) || root_parts.next() != Some(Component::RootDir)
        || root_parts.next().is_some()
    {
        return Err(ReceiptError::UnsafePath);
    }
    let mut directories = vec![root];
    for part in parts {
        let Component::Normal(name) = part else {
            return Err(ReceiptError::UnsafePath);
        };
        if !ordinary_name(name) {
            return Err(ReceiptError::UnsafePath);
        }
        path.push(name);
        let directory = open_directory(&path)?;
        require_exact_name(&directory, &path)?;
        directories.push(directory);
    }
    Ok((path, directories))
}

fn ordinary_name(name: &OsStr) -> bool {
    let bytes = name.as_encoded_bytes();
    bytes.last().is_some_and(|last| !b". ".contains(last))
        && bytes
            .iter()
            .all(|unit| *unit >= b' ' && !b"\"*/:<>?\\|".contains(unit))
}

fn no_follow() -> OpenOptions {
    let mut options = OpenOptions::new();
    // Hold directories and files against concurrent replacement and write access.
    options
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    options
}

fn open_directory(path: &Path) -> Result<File, ReceiptError> {
    let file = no_follow()
        .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
        .open(path)
        .map_err(|_| ReceiptError::Unavailable)?;
    verify_object(&file, true)?;
    Ok(file)
}

fn open_evidence_file(path: &Path) -> Result<File, ReceiptError> {
    let file = no_follow()
        .read(true)
        .open(path)
        .map_err(|_| ReceiptError::Unavailable)?;
    verify_object(&file, false)?;
    require_exact_name(&file, path)?;
    Ok(file)
}

fn verify_object(file: &File, directory: bool) -> Result<(), ReceiptError> {
    let handle = file.as_raw_handle();
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file owns a live handle and info is a writable output buffer.
    if unsafe { GetFileType(handle) } != FILE_TYPE_DISK {
        return Err(ReceiptError::UnsafePath);
    }
    // SAFETY: handle and info remain live for the metadata query.
    if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
        return Err(ReceiptError::Unavailable);
    }
    let attributes = info.dwFileAttributes;
    if attributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE) != 0
        || (attributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && info.nNumberOfLinks != 1)
    {
        return Err(ReceiptError::UnsafePath);
    }
    Ok(())
}

fn require_exact_name(file: &File, expected: &Path) -> Result<(), ReceiptError> {
    if final_name(file)?.as_os_str() != expected.as_os_str() {
        return Err(ReceiptError::UnsafePath);
    }
    Ok(())
}

fn final_name(file: &File) -> Result<PathBuf, ReceiptError> {
    let mut buffer = vec![0; 32_768];
    // SAFETY: file owns the handle and buffer is writable for the given length.
    let written = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            VOLUME_NAME_GUID,
        )
    } as usize;
    if written == 0 || written >= buffer.len() {
        return Err(ReceiptError::UnsafePath);
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..written])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::fs;

    const RUN_ID: &str = "8090c93d-2655-4c4a-9b29-72ad60dd7cc9";
    const LOG: &[u8] = b"synthetic test log\n";

    fn inbox() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("收据入口-")
            .tempdir()
            .unwrap()
    }

    fn receipt() -> Value {
        json!({
            "schema_version": 1,
            "run_id": RUN_ID,
            "kind": "test",
            "project_id": "project",
            "worktree_id": "worktree",
            "source_id": "source",
            "development_session_id": "session",
            "task_uuid": "task",
            "source_sha": "cb69367f467ca582e60b98c540a2323d503a2681",
            "environment": "development",
            "command": ["cargo.exe", "test", "--locked"],
            "started_at": "2024-02-29T23:59:59.009Z",
            "finished_at": "2024-03-01T00:00:00Z",
            "exit_code": 0,
            "log_sha256": hex::encode(Sha256::digest(LOG)),
            "total_count": 3,
            "failed_count": 0,
            "skipped_count": 1
        })
    }

    fn write_receipt(inbox: &Path, receipt: &Value) {
        fs::write(
            inbox.join(format!("{RUN_ID}.json")),
            serde_json::to_vec(receipt).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn matches_receipt_and_log_in_unicode_inbox() {
        let inbox = inbox();
        write_receipt(inbox.path(), &receipt());
        fs::write(inbox.path().join(format!("{RUN_ID}.log")), LOG).unwrap();
        let run = read_receipt(inbox.path(), RUN_ID).unwrap();
        assert!(run.kind == RunKind::Test);
        assert_eq!(run.command, ["cargo.exe", "test", "--locked"]);
        assert_eq!(run.total_count, Some(3));

        let mut build = receipt();
        for count in ["total_count", "failed_count", "skipped_count"] {
            build.as_object_mut().unwrap().remove(count);
        }
        build["kind"] = json!("build");
        build["source_sha"] = json!("a".repeat(64));
        build["exit_code"] = json!(1);
        write_receipt(inbox.path(), &build);
        let run = read_receipt(inbox.path(), RUN_ID).unwrap();
        assert!(run.kind == RunKind::Build);
        assert_eq!(run.exit_code, 1);
    }

    #[test]
    fn rejects_unverified_evidence_and_filename_aliases() {
        let inbox = inbox();
        let log = inbox.path().join(format!("{RUN_ID}.log"));
        write_receipt(inbox.path(), &receipt());
        for invalid in [
            "..\\outside",
            &format!("{RUN_ID}:private"),
            &RUN_ID.to_ascii_uppercase(),
        ] {
            assert!(matches!(
                read_receipt(inbox.path(), invalid),
                Err(ReceiptError::RunId)
            ));
        }
        assert!(matches!(
            read_receipt(inbox.path(), RUN_ID),
            Err(ReceiptError::Unavailable)
        ));
        fs::write(&log, b"wrong contents").unwrap();
        assert!(matches!(
            read_receipt(inbox.path(), RUN_ID),
            Err(ReceiptError::LogHash)
        ));
        fs::remove_file(&log).unwrap();
        fs::write(
            inbox
                .path()
                .join(format!("{}.log", RUN_ID.to_ascii_uppercase())),
            LOG,
        )
        .unwrap();
        // Depending on NTFS case sensitivity, either exact-name or open fails.
        assert!(matches!(
            read_receipt(inbox.path(), RUN_ID),
            Err(ReceiptError::UnsafePath | ReceiptError::Unavailable)
        ));
    }

    #[test]
    fn rejects_cross_inbox_links_and_oversized_files() {
        let inbox = inbox();
        let outside = tempfile::tempdir_in(inbox.path().parent().unwrap()).unwrap();
        let path = inbox.path().join(format!("{RUN_ID}.json"));
        let log = inbox.path().join(format!("{RUN_ID}.log"));
        let outside_log = outside.path().join("standalone.log");
        write_receipt(inbox.path(), &receipt());
        fs::write(&outside_log, LOG).unwrap();
        fs::hard_link(&outside_log, &log).unwrap();
        assert!(matches!(
            read_receipt(inbox.path(), RUN_ID),
            Err(ReceiptError::UnsafePath)
        ));
        fs::remove_file(&log).unwrap();
        File::create(&log)
            .unwrap()
            .set_len(MAX_LOG_BYTES + 1)
            .unwrap();
        assert!(matches!(
            read_receipt(inbox.path(), RUN_ID),
            Err(ReceiptError::Size)
        ));
        File::create(&path)
            .unwrap()
            .set_len(MAX_RECEIPT_BYTES + 1)
            .unwrap();
        assert!(matches!(
            read_receipt(inbox.path(), RUN_ID),
            Err(ReceiptError::Size)
        ));
    }

    #[test]
    fn keeps_ancestors_and_evidence_stable_while_reading() {
        let inbox = inbox();
        let directory = inbox.path().join("nested");
        fs::create_dir(&directory).unwrap();
        write_receipt(&directory, &receipt());
        let log = directory.join(format!("{RUN_ID}.log"));
        fs::write(&log, LOG).unwrap();

        let (_path, pins) = pin_inbox(&directory).unwrap();
        assert!(fs::rename(inbox.path(), inbox.path().with_extension("alias")).is_err());
        drop(pins);

        let writer = OpenOptions::new().write(true).open(&log).unwrap();
        assert!(matches!(
            read_receipt(&directory, RUN_ID),
            Err(ReceiptError::Unavailable)
        ));
        drop(writer);
        assert!(read_receipt(&directory, RUN_ID).is_ok());
    }

    #[test]
    fn rejects_duplicate_unknown_missing_and_invalid_fields() {
        let inbox = inbox();
        let mut missing = receipt();
        missing.as_object_mut().unwrap().remove("exit_code");
        write_receipt(inbox.path(), &missing);
        assert!(matches!(
            read_receipt(inbox.path(), RUN_ID),
            Err(ReceiptError::InvalidReceipt)
        ));
        let raw = serde_json::to_string(&receipt()).unwrap();
        let duplicate = format!(r#"{{"schema_version":1,{}"#, &raw[1..]);
        fs::write(inbox.path().join(format!("{RUN_ID}.json")), duplicate).unwrap();
        assert!(matches!(
            read_receipt(inbox.path(), RUN_ID),
            Err(ReceiptError::InvalidReceipt)
        ));

        for (key, value) in [
            ("schema_version", json!(2)),
            ("run_id", json!("6622d05e-f019-4c95-8e53-1d82db7845ff")),
            ("log_path", json!("C:\\other.txt")),
            ("started_at", json!("2026-02-29T23:59:59Z")),
            ("finished_at", json!("2024-02-29T23:59:59.0089Z")),
            ("finished_at", json!("2024-03-01T00:00:00+08:00")),
            ("source_sha", json!("cb69367")),
            ("source_sha", json!("0".repeat(40))),
            ("environment", json!("dev")),
            ("total_count", Value::Null),
            ("total_count", json!(0)),
            ("total_count", json!(-1)),
            ("failed_count", json!(1)),
            ("failed_count", json!(i64::MAX)),
            ("command", json!(["   ", "/c", "test"])),
            ("command", json!(["program", "--password=secret"])),
            ("command", json!(["program", "GITHUB_TOKEN=secret"])),
            (
                "command",
                json!(["program", "-H", "Authorization: Bearer secret"]),
            ),
            (
                "command",
                json!(["program", "https://user:pw@fixture.invalid"]),
            ),
        ] {
            let mut invalid = receipt();
            invalid[key] = value;
            write_receipt(inbox.path(), &invalid);
            assert!(
                matches!(
                    read_receipt(inbox.path(), RUN_ID),
                    Err(ReceiptError::InvalidReceipt)
                ),
                "{key}"
            );
        }
    }
}
