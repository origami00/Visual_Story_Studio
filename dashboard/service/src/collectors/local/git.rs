use serde::Serialize;
use std::collections::BTreeSet;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use thiserror::Error;

use super::paths::{checked_dir, excluded};

const MAX_RECORD_BYTES: usize = 8 * 1024 * 1024;
const MAX_CONFIG_BYTES: usize = 256 * 1024;
const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TRACKED_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;
const MAX_PATH_BYTES: usize = 4096;
const MAX_DEPTH: usize = 64;
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const SCAN_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Serialize)]
pub(crate) struct GitObservation {
    pub head_sha: String,
    pub branch: Option<String>,
    pub changes: Vec<FileChange>,
}

#[derive(Debug, Serialize)]
pub(crate) struct FileChange {
    pub relative_path: String,
    pub git_status: String,
}

#[derive(Debug, Error)]
pub(crate) enum GitError {
    #[error("Git executable is not a registered local executable")]
    Executable,
    #[error("Git administrative paths do not match the registered worktree")]
    Registration,
    #[error("Git metadata is unavailable, invalid, or unsupported")]
    Metadata,
    #[error("Git status depends on configuration outside the supported observation scope")]
    Configuration,
    #[error("Worktree entries are unavailable, invalid, or unsupported")]
    Worktree,
    #[error("Git observation exceeded its size or entry limit")]
    Limit,
    #[error("Git observation timed out")]
    Timeout,
    #[error("Git observation could not launch or read the installed executable")]
    Process,
    #[error("Git {operation} failed ({status})")]
    Exit {
        operation: &'static str,
        status: ExitStatus,
    },
    #[error("Git HEAD or index changed during observation")]
    Changed,
}

pub(super) fn observe(
    git_exe: &Path,
    common_dir: &Path,
    worktree: &Path,
) -> Result<GitObservation, GitError> {
    let git_exe = checked_executable(git_exe)?;
    let profile = ConfigLocations::platform(&git_exe)?;
    observe_registered(&git_exe, common_dir, worktree, &profile)
}

fn observe_registered(
    git_exe: &Path,
    common_dir: &Path,
    worktree: &Path,
    profile: &ConfigLocations,
) -> Result<GitObservation, GitError> {
    let deadline = Instant::now() + SCAN_TIMEOUT;
    let worktree = checked_dir(worktree).map_err(|_| GitError::Registration)?;
    let common = checked_dir(common_dir).map_err(|_| GitError::Registration)?;
    let admin = worktree_admin(&worktree, &common)?;
    let head = read_head(&admin, &common)?;
    let index = metadata_file(&admin.join("index"), MAX_RECORD_BYTES)?;
    let objects = checked_dir(&common.join("objects")).map_err(|_| GitError::Metadata)?;
    verify_objects(&objects, deadline)?;

    // Only checked rules and validated scalar settings enter the private Git directory.
    // Status uses an admitted copy of the index and the verified commit ID.
    let scratch = tempfile::tempdir().map_err(|_| GitError::Metadata)?;
    let git = IsolatedGit {
        executable: git_exe,
        worktree: &worktree,
        admin: scratch.path(),
        objects: &objects,
        deadline,
    };
    prepare_admin(&git, &head, &common, &index)?;
    let settings = configure_status(&git, &admin, &common, profile)?;
    let commit = git.run(
        "resolve HEAD",
        &["rev-parse", "--verify", "HEAD^{commit}"],
        None,
        false,
    )?;
    if line(&commit)? != head.sha {
        return Err(GitError::Metadata);
    }
    let index_entries = git.run(
        "read index",
        &["ls-files", "--sparse", "--stage", "-v", "-z", "--"],
        None,
        false,
    )?;
    let (tracked, filtered_index) = admitted_index(&index_entries, head.sha.len())?;
    fs::remove_file(git.admin.join("index")).map_err(|_| GitError::Metadata)?;
    git.run(
        "prepare index",
        &["update-index", "-z", "--index-info"],
        Some(filtered_index),
        false,
    )?;

    let untracked = walk_worktree(&worktree, &tracked, deadline)?;
    ensure_no_active_filters(&git, &settings.filters, &tracked)?;
    let status = git.run(
        "read status",
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=no",
            "--no-renames",
            "--ignore-submodules=dirty",
        ],
        None,
        false,
    )?;
    let mut changes = parse_status(&status)?;
    if !untracked.is_empty() {
        let ignored = git.run(
            "read ignores",
            &["check-ignore", "--stdin", "-z"],
            Some(path_records(&untracked)?),
            true,
        )?;
        let ignored: BTreeSet<_> = records(&ignored)?.collect();
        for path in untracked {
            if !ignored.contains(path.as_str()) {
                changes.insert((path, "??".into()));
            }
        }
    }

    if worktree_admin(&worktree, &common)? != admin
        || read_head(&admin, &common)? != head
        || metadata_file(&admin.join("index"), MAX_RECORD_BYTES)? != index
    {
        return Err(GitError::Changed);
    }
    within(deadline)?;
    Ok(GitObservation {
        head_sha: head.sha,
        branch: head.branch,
        changes: changes
            .into_iter()
            .map(|(relative_path, git_status)| FileChange {
                relative_path,
                git_status,
            })
            .collect(),
    })
}

fn checked_executable(path: &Path) -> Result<PathBuf, GitError> {
    #[cfg(windows)]
    let expected = "git.exe";
    #[cfg(not(windows))]
    let expected = "git";
    if !path.is_absolute()
        || !path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case(expected))
    {
        return Err(GitError::Executable);
    }
    let parent = checked_dir(path.parent().ok_or(GitError::Executable)?)
        .map_err(|_| GitError::Executable)?;
    let path = parent.join(expected);
    let stat = fs::symlink_metadata(&path).map_err(|_| GitError::Executable)?;
    if !stat.is_file() || reparse(&stat) {
        return Err(GitError::Executable);
    }
    Ok(path)
}

fn worktree_admin(worktree: &Path, common: &Path) -> Result<PathBuf, GitError> {
    let dot_git = worktree.join(".git");
    let stat = fs::symlink_metadata(&dot_git).map_err(|_| GitError::Registration)?;
    if reparse(&stat) {
        return Err(GitError::Registration);
    }
    if stat.is_dir() {
        let admin = checked_dir(&dot_git).map_err(|_| GitError::Registration)?;
        if admin == common && !metadata_exists(&admin.join("commondir"))? {
            return Ok(admin);
        }
        return Err(GitError::Registration);
    }

    let data = metadata_file(&dot_git, 4096)?;
    let pointer = line(&data)?
        .strip_prefix("gitdir: ")
        .ok_or(GitError::Registration)?;
    let trees = checked_dir(&common.join("worktrees")).map_err(|_| GitError::Registration)?;
    let name = Path::new(pointer)
        .file_name()
        .ok_or(GitError::Registration)?;
    let expected = trees.join(name);
    verify_pointer(worktree, pointer, &expected)?;
    let admin = checked_dir(&expected).map_err(|_| GitError::Registration)?;
    let shared = metadata_file(&admin.join("commondir"), 4096)?;
    if line(&shared)? != "../.." {
        return Err(GitError::Registration);
    }
    let back = metadata_file(&admin.join("gitdir"), 4096)?;
    verify_pointer(&admin, line(&back)?, &dot_git)?;
    Ok(admin)
}

fn verify_pointer(base: &Path, pointer: &str, expected: &Path) -> Result<(), GitError> {
    let path = Path::new(git_path(Path::new(pointer))?);
    let mut target = if path.is_absolute() {
        PathBuf::new()
    } else {
        PathBuf::from(git_path(base)?)
    };
    let mut has_name = path.is_absolute();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if !has_name && target.pop() => {}
            Component::ParentDir => return Err(GitError::Registration),
            Component::Prefix(_) | Component::RootDir if !path.is_absolute() => {
                return Err(GitError::Registration);
            }
            Component::Normal(name) => {
                relative_windows_path(name.to_str().ok_or(GitError::Registration)?)?;
                target.push(name);
                has_name = true;
            }
            _ => target.push(part),
        }
    }
    let expected = Path::new(git_path(expected)?);
    if target
        .components()
        .map(|part| path_case(part.as_os_str().to_string_lossy().as_ref()))
        .ne(expected
            .components()
            .map(|part| path_case(part.as_os_str().to_string_lossy().as_ref())))
    {
        return Err(GitError::Registration);
    }
    Ok(())
}

#[derive(PartialEq, Eq)]
struct Head {
    sha: String,
    branch: Option<String>,
}

fn read_head(admin: &Path, common: &Path) -> Result<Head, GitError> {
    let data = metadata_file(&admin.join("HEAD"), 4096)?;
    let head = line(&data)?;
    let Some(branch) = head.strip_prefix("ref: refs/heads/") else {
        return Ok(Head {
            sha: object_id(head)?.into(),
            branch: None,
        });
    };
    let branch = relative_windows_path(branch)?;
    if branch.contains("@{")
        || branch.contains("..")
        || branch.split('/').any(|part| {
            part.starts_with('.')
                || part.ends_with('.')
                || part.ends_with(".lock")
                || part
                    .bytes()
                    .any(|b| matches!(b, b' ' | b'~' | b'^' | b'?' | b'*' | b'['))
        })
    {
        return Err(GitError::Metadata);
    }

    let references = common.join("refs/heads");
    let loose = references.join(branch);
    let sha = if optional_directories(common, loose.parent().ok_or(GitError::Metadata)?)?
        && metadata_exists(&loose)?
    {
        object_id(line(&metadata_file(&loose, 4096)?)?)?.to_owned()
    } else {
        let packed = metadata_file(&common.join("packed-refs"), MAX_RECORD_BYTES)?;
        let packed = std::str::from_utf8(&packed).map_err(|_| GitError::Metadata)?;
        let expected = format!("refs/heads/{branch}");
        let mut found = packed.lines().filter_map(|line| {
            let (sha, name) = line.split_once(' ')?;
            (name == expected).then_some(sha)
        });
        let sha = object_id(found.next().ok_or(GitError::Metadata)?)?.to_owned();
        if found.next().is_some() {
            return Err(GitError::Metadata);
        }
        sha
    };
    Ok(Head {
        sha,
        branch: Some(branch.into()),
    })
}

fn optional_directories(root: &Path, target: &Path) -> Result<bool, GitError> {
    let relative = target.strip_prefix(root).map_err(|_| GitError::Metadata)?;
    let mut current = root.to_path_buf();
    for part in relative.components() {
        let Component::Normal(part) = part else {
            return Err(GitError::Metadata);
        };
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(stat) if stat.is_dir() && !reparse(&stat) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            _ => return Err(GitError::Metadata),
        }
    }
    Ok(true)
}

fn verify_objects(objects: &Path, deadline: Instant) -> Result<(), GitError> {
    let mut dirs = vec![(objects.to_path_buf(), 0)];
    let mut count = 0;
    let mut path_bytes = 0;
    while let Some((directory, depth)) = dirs.pop() {
        for entry in fs::read_dir(&directory).map_err(|_| GitError::Metadata)? {
            within(deadline)?;
            count += 1;
            if count > MAX_ENTRIES || depth > MAX_DEPTH {
                return Err(GitError::Limit);
            }
            let entry = entry.map_err(|_| GitError::Metadata)?;
            let name = entry.file_name();
            let path = entry.path();
            path_bytes += path.as_os_str().len();
            if path_bytes > MAX_RECORD_BYTES {
                return Err(GitError::Limit);
            }
            if directory.parent() == Some(objects)
                && directory
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("info"))
                && (name.eq_ignore_ascii_case("alternates")
                    || name.eq_ignore_ascii_case("http-alternates"))
            {
                return Err(GitError::Metadata);
            }
            let stat = fs::symlink_metadata(&path).map_err(|_| GitError::Metadata)?;
            if reparse(&stat) || (!stat.is_dir() && !stat.is_file()) {
                return Err(GitError::Metadata);
            }
            if stat.is_dir() {
                dirs.push((path, depth + 1));
            }
        }
    }
    Ok(())
}

fn prepare_admin(
    git: &IsolatedGit<'_>,
    head: &Head,
    common: &Path,
    index: &[u8],
) -> Result<(), GitError> {
    let write = |name: &str, data: &[u8]| {
        fs::write(git.admin.join(name), data).map_err(|_| GitError::Metadata)
    };
    for name in ["objects", "refs", "info"] {
        fs::create_dir(git.admin.join(name)).map_err(|_| GitError::Metadata)?;
    }
    write("HEAD", format!("{}\n", head.sha).as_bytes())?;
    write("index", index)?;
    let mut config = String::new();
    if head.sha.len() == 64 {
        config.push_str("[core]\nrepositoryFormatVersion=1\n[extensions]\nobjectFormat=sha256\n");
    }
    write("config", config.as_bytes())?;
    let info = common.join("info");
    if optional_directories(common, &info)? {
        for name in ["exclude", "attributes"] {
            if metadata_exists(&info.join(name))? {
                let data = metadata_file(&info.join(name), MAX_RECORD_BYTES)?;
                write(&format!("info/{name}"), &data)?;
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct ConfigLocations {
    configs: Vec<PathBuf>,
    ignore: Option<PathBuf>,
    attributes: Vec<PathBuf>,
}

impl ConfigLocations {
    #[cfg(windows)]
    fn platform(executable: &Path) -> Result<Self, GitError> {
        // Git for Windows may be launched through cmd/git.exe or mingw*/bin/git.exe.
        let has_name = |path: &Path, expected: &str| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(expected))
        };
        let executable_dir = executable.parent().ok_or(GitError::Configuration)?;
        let prefix = executable_dir.parent().ok_or(GitError::Configuration)?;
        let install = if has_name(executable_dir, "cmd") {
            prefix
        } else if has_name(executable_dir, "bin")
            && (has_name(prefix, "mingw64") || has_name(prefix, "mingw32"))
        {
            prefix.parent().ok_or(GitError::Configuration)?
        } else {
            return Err(GitError::Configuration);
        };
        let mut paths = Self::default();
        if let Some(program_data) = std::env::var_os("ProgramData") {
            paths
                .configs
                .push(PathBuf::from(program_data).join("Git/config"));
        }
        paths.configs.push(install.join("etc/gitconfig"));
        paths.attributes.push(install.join("etc/gitattributes"));
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or(GitError::Configuration)?;
        let xdg = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
            .join("git");
        paths.configs.push(xdg.join("config"));
        paths.configs.push(home.join(".gitconfig"));
        paths.ignore = Some(xdg.join("ignore"));
        paths.attributes.push(xdg.join("attributes"));
        Ok(paths)
    }

    #[cfg(not(windows))]
    fn platform(_: &Path) -> Result<Self, GitError> {
        Err(GitError::Configuration)
    }
}

#[derive(Default)]
struct StatusSettings {
    autocrlf: Option<&'static str>,
    eol: Option<&'static str>,
    worktree_config: bool,
    filters: BTreeSet<String>,
}

impl StatusSettings {
    fn read_layer(&mut self, git: &IsolatedGit<'_>, path: &Path) -> Result<(), GitError> {
        let Some(data) = optional_file(path, MAX_CONFIG_BYTES)? else {
            return Ok(());
        };
        let output = git.run(
            "read status settings",
            &[
                "config", "--file", "-", "--no-includes", "--null", "--get-regexp",
                r"^(core\.(autocrlf|eol|attributesfile|excludesfile|bare|worktree)|extensions\.worktreeconfig|include\.path|includeif\..*\.path|filter\..*\.(clean|process|required))$",
            ],
            Some(data),
            true,
        )?;
        for record in records(&output)? {
            let (key, value) = record.split_once('\n').unwrap_or((record, ""));
            let lower = value.to_ascii_lowercase();
            match key {
                "core.autocrlf" => {
                    self.autocrlf = Some(if lower == "input" {
                        "input"
                    } else if config_bool(record, value)? {
                        "true"
                    } else {
                        "false"
                    })
                }
                "core.eol" => {
                    self.eol = Some(match lower.as_str() {
                        "lf" => "lf",
                        "crlf" => "crlf",
                        "native" => "native",
                        _ => return Err(GitError::Configuration),
                    })
                }
                "extensions.worktreeconfig" => self.worktree_config = config_bool(record, value)?,
                "core.bare" if !config_bool(record, value)? => {}
                key if key.starts_with("filter.") => {
                    let (name, property) = key["filter.".len()..]
                        .rsplit_once('.')
                        .ok_or(GitError::Configuration)?;
                    if (property == "required" && config_bool(record, value)?)
                        || (property != "required" && !value.is_empty())
                    {
                        self.filters.insert(name.to_owned());
                    }
                }
                // Includes and explicitly redirected rules may live outside registered roots.
                _ => return Err(GitError::Configuration),
            }
        }
        Ok(())
    }
}

fn config_bool(record: &str, value: &str) -> Result<bool, GitError> {
    Ok(match value.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" => true,
        "false" | "no" | "off" => false,
        "" => !record.contains('\n'),
        value => value.parse::<i32>().map_err(|_| GitError::Configuration)? != 0,
    })
}

fn optional_file(path: &Path, limit: usize) -> Result<Option<Vec<u8>>, GitError> {
    let root = path
        .ancestors()
        .last()
        .filter(|root| root.is_absolute())
        .ok_or(GitError::Configuration)?;
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if !matches!(root.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return Err(GitError::Configuration);
        }
    }
    let parent = path.parent().ok_or(GitError::Configuration)?;
    if !optional_directories(root, parent)? || !metadata_exists(path)? {
        return Ok(None);
    }
    metadata_file(path, limit).map(Some)
}

fn configure_status(
    git: &IsolatedGit<'_>,
    admin: &Path,
    common: &Path,
    profile: &ConfigLocations,
) -> Result<StatusSettings, GitError> {
    let mut settings = StatusSettings::default();
    for path in &profile.configs {
        settings.read_layer(git, path)?;
    }
    settings.read_layer(git, &common.join("config"))?;
    if settings.worktree_config {
        settings.read_layer(git, &admin.join("config.worktree"))?;
    }
    let mut config = File::options()
        .append(true)
        .open(git.admin.join("config"))
        .map_err(|_| GitError::Metadata)?;
    writeln!(config, "[core]").map_err(|_| GitError::Metadata)?;
    for (key, value) in [("autocrlf", settings.autocrlf), ("eol", settings.eol)] {
        if let Some(value) = value {
            writeln!(config, "{key}={value}").map_err(|_| GitError::Metadata)?;
        }
    }
    if let Some(path) = &profile.ignore
        && let Some(bytes) = optional_file(path, MAX_RECORD_BYTES)?
    {
        fs::write(git.admin.join("global-ignore"), bytes).map_err(|_| GitError::Metadata)?;
    }
    let mut attributes = Vec::new();
    for path in &profile.attributes {
        if let Some(bytes) = optional_file(path, MAX_RECORD_BYTES)? {
            if attributes.len() + bytes.len() + 1 > MAX_RECORD_BYTES {
                return Err(GitError::Limit);
            }
            attributes.extend_from_slice(&bytes);
            attributes.push(b'\n');
        }
    }
    if !attributes.is_empty() {
        fs::write(git.admin.join("global-attributes"), attributes)
            .map_err(|_| GitError::Metadata)?;
    }
    Ok(settings)
}

fn ensure_no_active_filters(
    git: &IsolatedGit<'_>,
    filters: &BTreeSet<String>,
    tracked: &BTreeSet<String>,
) -> Result<(), GitError> {
    if !filters.is_empty() && !tracked.is_empty() {
        let output = git.run(
            "read filter attributes",
            &["check-attr", "--stdin", "-z", "filter"],
            Some(path_records(tracked)?),
            false,
        )?;
        let mut records = records(&output)?;
        for path in tracked {
            if records.next() != Some(path) || records.next() != Some("filter") {
                return Err(GitError::Metadata);
            }
            let attribute = records.next().ok_or(GitError::Metadata)?;
            if filters.contains(attribute) {
                return Err(GitError::Configuration);
            }
        }
        if records.next().is_some() {
            return Err(GitError::Metadata);
        }
    }
    Ok(())
}

fn path_records(paths: &BTreeSet<String>) -> Result<Vec<u8>, GitError> {
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path.as_bytes());
        input.push(0);
        if input.len() > MAX_RECORD_BYTES {
            return Err(GitError::Limit);
        }
    }
    Ok(input)
}

fn admitted_index(output: &[u8], oid_len: usize) -> Result<(BTreeSet<String>, Vec<u8>), GitError> {
    let mut tracked = BTreeSet::new();
    let mut filtered = Vec::new();
    for record in records(output)? {
        let (header, path) = record.split_once('\t').ok_or(GitError::Metadata)?;
        let path = relative_windows_path(path)?;
        if excluded(Path::new(path)) {
            continue;
        }
        let (flag, entry) = header.split_once(' ').ok_or(GitError::Metadata)?;
        let mut tokens = entry.split(' ');
        let mode = tokens.next().ok_or(GitError::Metadata)?;
        let oid = object_id(tokens.next().ok_or(GitError::Metadata)?)?;
        let stage = tokens.next().ok_or(GitError::Metadata)?;
        if !matches!(flag, "H" | "M")
            || !matches!(mode, "100644" | "100755")
            || oid.len() != oid_len
            || !matches!(stage, "0" | "1" | "2" | "3")
            || tokens.next().is_some()
        {
            return Err(GitError::Metadata);
        }
        tracked.insert(path.to_owned());
        filtered.extend_from_slice(entry.as_bytes());
        filtered.push(b'\t');
        filtered.extend_from_slice(path.as_bytes());
        filtered.push(0);
    }
    Ok((tracked, filtered))
}

fn walk_worktree(
    root: &Path,
    tracked: &BTreeSet<String>,
    deadline: Instant,
) -> Result<BTreeSet<String>, GitError> {
    let mut untracked = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut seen_by_case = BTreeSet::new();
    let tracked_by_case: BTreeSet<_> = tracked.iter().map(|path| path_case(path)).collect();
    if tracked_by_case.len() != tracked.len() {
        return Err(GitError::Worktree);
    }
    let mut dirs = vec![(root.to_path_buf(), String::new(), 0)];
    let mut count = 0;
    let mut bytes = 0;
    let mut path_bytes = 0;
    while let Some((directory, prefix, depth)) = dirs.pop() {
        for entry in fs::read_dir(directory).map_err(|_| GitError::Worktree)? {
            within(deadline)?;
            count += 1;
            if count > MAX_ENTRIES || depth > MAX_DEPTH {
                return Err(GitError::Limit);
            }
            let entry = entry.map_err(|_| GitError::Worktree)?;
            let name = entry.file_name();
            let name = name.to_str().ok_or(GitError::Worktree)?;
            let path = format!("{prefix}{name}");
            if excluded(Path::new(&path)) {
                continue;
            }
            relative_windows_path(&path)?;
            path_bytes += path.len() + 1;
            if path_bytes > MAX_RECORD_BYTES {
                return Err(GitError::Limit);
            }
            let key = path_case(&path);
            if !seen_by_case.insert(key.clone()) {
                return Err(GitError::Worktree);
            }
            seen.insert(path.clone());
            let stat = fs::symlink_metadata(entry.path()).map_err(|_| GitError::Worktree)?;
            if reparse(&stat) || (!stat.is_dir() && !stat.is_file()) {
                return Err(GitError::Worktree);
            }
            if stat.is_dir() {
                // A nested repository changes Git's traversal semantics and needs its own registration.
                if metadata_exists(&entry.path().join(".git"))? {
                    return Err(GitError::Worktree);
                }
                dirs.push((entry.path(), format!("{path}/"), depth + 1));
                continue;
            }
            let is_tracked = tracked.contains(&path);
            if !is_tracked && tracked_by_case.contains(&key) {
                return Err(GitError::Worktree);
            }
            if is_tracked
                || name.eq_ignore_ascii_case(".gitignore")
                || name.eq_ignore_ascii_case(".gitattributes")
            {
                // Git may read these files. A hard link would bypass path exclusions.
                crate::runtime::check_collection_file(&entry.path())
                    .map_err(|_| GitError::Worktree)?;
                bytes += stat.len();
                if stat.len() > MAX_FILE_BYTES || bytes > MAX_TRACKED_BYTES {
                    return Err(GitError::Limit);
                }
            }
            if !is_tracked {
                untracked.insert(path);
            }
        }
    }
    // A missing index spelling must really be absent. In particular a Windows 8.3
    // alias must not let Git access an unenumerated or excluded path.
    for path in tracked {
        within(deadline)?;
        let mut prefix = String::new();
        for part in path.split('/') {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            if !seen.contains(&prefix) {
                match fs::symlink_metadata(root.join(&prefix)) {
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                        ) => {}
                    _ => return Err(GitError::Worktree),
                }
                break;
            }
        }
    }
    Ok(untracked)
}

fn path_case(value: &str) -> String {
    #[cfg(windows)]
    return value.to_lowercase();
    #[cfg(not(windows))]
    value.to_owned()
}

fn parse_status(output: &[u8]) -> Result<BTreeSet<(String, String)>, GitError> {
    let mut changes = BTreeSet::new();
    for record in records(output)? {
        let bytes = record.as_bytes();
        if bytes.len() < 4
            || bytes[2] != b' '
            || !bytes[..2].iter().all(|byte| b" MADTUC".contains(byte))
            || bytes[..2] == *b"  "
        {
            return Err(GitError::Metadata);
        }
        let path = relative_windows_path(&record[3..])?;
        if !excluded(Path::new(path)) && !changes.insert((path.to_owned(), record[..2].to_owned()))
        {
            return Err(GitError::Metadata);
        }
    }
    Ok(changes)
}

pub(super) fn relative_windows_path(value: &str) -> Result<&str, GitError> {
    if value.len() > MAX_PATH_BYTES {
        return Err(GitError::Limit);
    }
    if value.is_empty()
        || value
            .bytes()
            .any(|byte| byte < 32 || byte == 127 || b"\\:\"<>|?*".contains(&byte))
        || value.split('/').any(|part| {
            let stem = part
                .split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase();
            let indexed_device = stem
                .strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT"));
            part.is_empty()
                || part.ends_with('.')
                || part.ends_with(' ')
                || matches!(
                    stem.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                )
                || indexed_device.is_some_and(|suffix| {
                    matches!(
                        suffix,
                        "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
        })
    {
        return Err(GitError::Metadata);
    }
    Ok(value)
}

fn metadata_exists(path: &Path) -> Result<bool, GitError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(GitError::Metadata),
    }
}

fn reparse(stat: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        stat.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        stat.file_type().is_symlink()
    }
}

fn metadata_file(path: &Path, limit: usize) -> Result<Vec<u8>, GitError> {
    crate::runtime::check_collection_file(path).map_err(|_| GitError::Metadata)?;
    let stat = fs::symlink_metadata(path).map_err(|_| GitError::Metadata)?;
    if reparse(&stat) || !stat.is_file() {
        return Err(GitError::Metadata);
    }
    if stat.len() > limit as u64 {
        return Err(GitError::Limit);
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).map_err(|_| GitError::Metadata)?;
    if reparse(&file.metadata().map_err(|_| GitError::Metadata)?) {
        return Err(GitError::Metadata);
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| GitError::Metadata)?;
    if bytes.len() > limit {
        return Err(GitError::Limit);
    }
    Ok(bytes)
}

fn line(bytes: &[u8]) -> Result<&str, GitError> {
    let value = std::str::from_utf8(bytes).map_err(|_| GitError::Metadata)?;
    let value = value.strip_suffix('\n').unwrap_or(value);
    let value = value.strip_suffix('\r').unwrap_or(value);
    if value.is_empty() || value.bytes().any(|byte| byte < 32 || byte == 127) {
        return Err(GitError::Metadata);
    }
    Ok(value)
}

fn object_id(value: &str) -> Result<&str, GitError> {
    if !matches!(value.len(), 40 | 64)
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        || value.bytes().all(|byte| byte == b'0')
    {
        return Err(GitError::Metadata);
    }
    Ok(value)
}

fn records(bytes: &[u8]) -> Result<impl Iterator<Item = &str>, GitError> {
    let value = std::str::from_utf8(bytes).map_err(|_| GitError::Metadata)?;
    if !bytes.is_empty() && bytes.last() != Some(&0) {
        return Err(GitError::Metadata);
    }
    Ok(value.split_terminator('\0'))
}

fn within(deadline: Instant) -> Result<(), GitError> {
    if Instant::now() >= deadline {
        Err(GitError::Timeout)
    } else {
        Ok(())
    }
}

struct IsolatedGit<'a> {
    executable: &'a Path,
    worktree: &'a Path,
    admin: &'a Path,
    objects: &'a Path,
    deadline: Instant,
}

impl IsolatedGit<'_> {
    fn run(
        &self,
        operation: &'static str,
        argv: &[&str],
        input: Option<Vec<u8>>,
        allow_no_match: bool,
    ) -> Result<Vec<u8>, GitError> {
        within(self.deadline)?;
        let mut command = Command::new(self.executable);
        command
            .current_dir(self.admin)
            .env_clear()
            .env("GIT_DIR", git_path(self.admin)?)
            .env("GIT_WORK_TREE", git_path(self.worktree)?)
            .env("GIT_OBJECT_DIRECTORY", git_path(self.objects)?)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.admin.join("no-global-config"))
            .env("HOME", self.admin)
            .env("XDG_CONFIG_HOME", self.admin.join("no-xdg"))
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("LC_ALL", "C")
            .arg("-c")
            .arg(format!(
                "core.excludesFile={}",
                git_path(&self.admin.join("global-ignore"))?
            ))
            .arg("-c")
            .arg(format!(
                "core.attributesFile={}",
                git_path(&self.admin.join("global-attributes"))?
            ))
            .args([
                "--no-pager",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.untrackedCache=false",
                "-c",
                "core.commitGraph=false",
                "-c",
                "core.multiPackIndex=false",
                "-c",
                "core.fileMode=false",
                "-c",
                "core.protectNTFS=true",
                "-c",
                "core.longPaths=true",
                "-c",
                "core.ignoreStat=false",
                "-c",
                "core.splitIndex=false",
                "-c",
                "core.sparseCheckout=false",
            ])
            .args(argv)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
            command.creation_flags(CREATE_NO_WINDOW);
            if let Some(system_root) = std::env::var_os("SystemRoot") {
                command.env("SystemRoot", system_root);
            }
        }
        let mut child = command.spawn().map_err(|_| GitError::Process)?;
        let stdout = child.stdout.take().ok_or(GitError::Process)?;
        let reader = thread::spawn(move || {
            let mut output = Vec::new();
            stdout
                .take(MAX_RECORD_BYTES as u64 + 1)
                .read_to_end(&mut output)?;
            Ok::<_, io::Error>(output)
        });
        let writer = input.map(|input| {
            let mut stdin = child.stdin.take().expect("piped Git stdin");
            thread::spawn(move || stdin.write_all(&input))
        });
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) if within(self.deadline).is_ok() => thread::sleep(POLL_INTERVAL),
                Ok(None) => break Err(GitError::Timeout),
                Err(_) => break Err(GitError::Process),
            }
        };
        if status.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let output = reader
            .join()
            .map_err(|_| GitError::Process)?
            .map_err(|_| GitError::Process)?;
        let input_result = writer.map(|writer| writer.join());
        let status = status?;
        if output.len() > MAX_RECORD_BYTES {
            return Err(GitError::Limit);
        }
        if !status.success() && !(allow_no_match && status.code() == Some(1) && output.is_empty()) {
            return Err(GitError::Exit { operation, status });
        }
        if let Some(input_result) = input_result {
            input_result
                .map_err(|_| GitError::Process)?
                .map_err(|_| GitError::Process)?;
        }
        Ok(output)
    }
}

fn git_path(path: &Path) -> Result<&str, GitError> {
    let path = path.to_str().ok_or(GitError::Metadata)?;
    #[cfg(windows)]
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git_executable() -> PathBuf {
        let path = std::env::var_os("PATH").expect("test Git search path");
        let name = if cfg!(windows) { "git.exe" } else { "git" };
        std::env::split_paths(&path)
            .find_map(|directory| checked_executable(&directory.join(name)).ok())
            .expect("test Git executable")
    }

    fn fixture_git(executable: &Path, root: &Path, args: &[&str]) {
        let mut command = Command::new(executable);
        command
            .current_dir(root)
            .env_clear()
            .env("HOME", root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", root.join("no-global"))
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
            ])
            .args(args);
        if let Some(system_root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", system_root);
        }
        let output = command.output().expect("fixture Git");
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn fixture_observe(git: &Path, common: &Path, tree: &Path) -> Result<GitObservation, GitError> {
        observe_registered(git, common, tree, &ConfigLocations::default())
    }

    fn changes(observation: GitObservation) -> BTreeSet<(String, String)> {
        observation
            .changes
            .into_iter()
            .map(|item| (item.relative_path, item.git_status))
            .collect()
    }

    #[test]
    fn observes_exact_worktrees_with_chinese_paths_and_exclusions() {
        let git = git_executable();
        let fixture = tempfile::tempdir().unwrap();
        let main = fixture.path().join("primary");
        let linked = fixture.path().join("辅助工作树");
        fs::create_dir(&main).unwrap();
        fixture_git(&git, &main, &["init", "-b", "main"]);
        fs::write(main.join(".gitignore"), "*.ignored\n").unwrap();
        fs::write(main.join(".gitattributes"), "missing.txt filter=trap\n").unwrap();
        fs::write(main.join("跟踪.txt"), "initial\n").unwrap();
        fixture_git(
            &git,
            &main,
            &["add", "--", ".gitignore", ".gitattributes", "跟踪.txt"],
        );
        fixture_git(&git, &main, &["commit", "-m", "synthetic fixture"]);
        fixture_git(
            &git,
            &main,
            &["worktree", "add", "--detach", linked.to_str().unwrap()],
        );

        let common = main.join(".git");
        let initial = fixture_observe(&git, &common, &main).unwrap();
        assert_eq!(initial.branch.as_deref(), Some("main"));
        assert!(initial.changes.is_empty());
        fixture_git(&git, &main, &["pack-refs", "--all"]);
        assert_eq!(
            fixture_observe(&git, &common, &main).unwrap().head_sha,
            initial.head_sha
        );

        fs::write(main.join("跟踪.txt"), "staged\n").unwrap();
        fixture_git(&git, &main, &["add", "--", "跟踪.txt"]);
        fs::write(main.join("跟踪.txt"), "unstaged\n").unwrap();
        fs::write(main.join("新增.txt"), "untracked\n").unwrap();
        fs::write(main.join("文件.ignored"), "ignored\n").unwrap();
        assert!(excluded(Path::new(".env")));
        fs::write(main.join(".env"), "excluded synthetic value\n").unwrap();
        fixture_git(&git, &main, &["add", "--", ".env"]);

        // These command values are source data. Neither may be executed during a scan.
        fixture_git(
            &git,
            &main,
            &["config", "filter.trap.clean", "invalid-clean-command"],
        );
        fixture_git(&git, &main, &["config", "filter.trap.required", "true"]);
        fixture_git(
            &git,
            &main,
            &["config", "core.fsmonitor", "invalid-fsmonitor-command"],
        );

        let actual = fixture_observe(&git, &common, &main).unwrap();
        assert_eq!(actual.head_sha, initial.head_sha);
        assert_eq!(actual.branch.as_deref(), Some("main"));
        assert_eq!(
            changes(actual),
            BTreeSet::from([
                ("跟踪.txt".into(), "MM".into()),
                ("新增.txt".into(), "??".into())
            ])
        );

        fs::write(linked.join("辅助.txt"), "different worktree\n").unwrap();
        let detached = fixture_observe(&git, &common, &linked).unwrap();
        assert_eq!(detached.head_sha, initial.head_sha);
        assert_eq!(detached.branch, None);
        assert_eq!(detached.changes.len(), 1);
        assert_eq!(detached.changes[0].relative_path, "辅助.txt");
        assert!(matches!(
            fixture_observe(&git, &common, &linked.join("missing")),
            Err(GitError::Registration)
        ));
        fs::write(linked.join(".git"), "gitdir: ../unregistered\n").unwrap();
        assert!(matches!(
            fixture_observe(&git, &common, &linked),
            Err(GitError::Registration)
        ));

        fs::write(main.join(".gitattributes"), "跟踪.txt filter=trap\n").unwrap();
        assert!(matches!(
            fixture_observe(&git, &common, &main),
            Err(GitError::Configuration)
        ));
        fs::write(common.join("broken-config"), "[broken\n").unwrap();
        let mut config = File::options()
            .append(true)
            .open(common.join("config"))
            .unwrap();
        config
            .write_all(b"\n[include]\npath = broken-config\n")
            .unwrap();
        assert!(matches!(
            fixture_observe(&git, &common, &main),
            Err(GitError::Configuration)
        ));
    }

    #[test]
    fn uses_verified_eol_and_ignore_layers_and_preserves_both_status_rows() {
        let git = git_executable();
        let fixture = tempfile::tempdir().unwrap();
        let tree = fixture.path().join("checkout");
        fs::create_dir(&tree).unwrap();
        fixture_git(&git, &tree, &["init", "-b", "main"]);
        fixture_git(&git, &tree, &["config", "core.autocrlf", "true"]);
        let common = tree.join(".git");
        fs::write(tree.join("checkout.txt"), b"ordinary CRLF\r\n").unwrap();
        fixture_git(&git, &tree, &["add", "checkout.txt"]);
        fixture_git(&git, &tree, &["commit", "-m", "CRLF fixture"]);
        assert!(
            fixture_observe(&git, &common, &tree)
                .unwrap()
                .changes
                .is_empty()
        );

        fs::write(common.join("info/exclude"), "*.local-ignore\n").unwrap();
        fs::write(common.join("info/attributes"), "checkout.txt text\n").unwrap();
        fs::write(tree.join("local.local-ignore"), b"ignored\n").unwrap();
        fs::write(tree.join("profile.profile-ignore"), b"ignored\n").unwrap();
        let profile_config = fixture.path().join("profile-config");
        let profile_ignore = fixture.path().join("profile-ignore");
        fs::write(&profile_config, "[core]\nautocrlf=false\neol=lf\n").unwrap();
        fs::write(&profile_ignore, "*.profile-ignore\n").unwrap();
        let layers = ConfigLocations {
            configs: vec![profile_config],
            ignore: Some(profile_ignore),
            ..ConfigLocations::default()
        };
        assert!(
            observe_registered(&git, &common, &tree, &layers)
                .unwrap()
                .changes
                .is_empty()
        );

        fs::write(tree.join("checkout.txt"), b"real edit\r\n").unwrap();
        assert_eq!(
            changes(observe_registered(&git, &common, &tree, &layers).unwrap()),
            BTreeSet::from([("checkout.txt".into(), " M".into())])
        );
        fixture_git(&git, &tree, &["rm", "--cached", "checkout.txt"]);
        assert_eq!(
            changes(observe_registered(&git, &common, &tree, &layers).unwrap()),
            BTreeSet::from([
                ("checkout.txt".into(), "D ".into()),
                ("checkout.txt".into(), "??".into())
            ])
        );
    }

    #[test]
    fn rejects_invalid_records_and_path_aliases() {
        assert!(parse_status(b"M  path\0invalid\0").is_err());
        assert!(parse_status(b"M  other/../path\0").is_err());
        assert!(parse_status(b"M  other/CON.txt\0").is_err());
        assert!(parse_status(b"M  other/file.txt:stream\0").is_err());
        assert!(parse_status(b"M  other/escaped\\path\0").is_err());
        assert!(parse_status(b"M  missing-terminator").is_err());
    }
}
