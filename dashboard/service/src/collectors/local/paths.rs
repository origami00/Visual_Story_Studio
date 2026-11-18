use super::LocalPaths;
use crate::runtime::{pin_base, pin_executable};
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};

fn unsafe_path() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "unsafe local collector path")
}

pub(super) fn checked_dir(path: &Path) -> io::Result<PathBuf> {
    pin_base(path)
        .map(|(path, _)| path)
        .map_err(|_| unsafe_path())
}

/// Check components before descending. The collector never needs excluded file contents.
pub(super) fn excluded(relative: &Path) -> bool {
    relative.components().any(|component| {
        let Component::Normal(name) = component else {
            return true;
        };
        let Some(name) = name.to_str() else {
            return true;
        };
        let lower = name.to_ascii_lowercase();
        matches!(
            lower.as_str(),
            ".git"
                | ".codex"
                | ".claude"
                | ".ssh"
                | ".aws"
                | ".azure"
                | ".gnupg"
                | ".npmrc"
                | ".pypirc"
                | ".netrc"
                | "_netrc"
                | ".git-credentials"
                | ".venv"
                | "venv"
                | "node_modules"
                | "target"
                | "dist"
                | "build"
                | ".cache"
                | "cache"
                | "__pycache__"
                | ".next"
                | "coverage"
                | "logs"
                | "assets"
                | "asset"
                | "用户资产"
                | "素材"
                | "资源"
                | "备份"
                | "backup"
                | "backups"
                | "data"
                | "databases"
                | "secrets"
                | "private"
                | "credentials"
                | "id_rsa"
                | "id_ed25519"
                | "id_ecdsa"
                | "id_dsa"
        ) || lower.starts_with(".env")
            || lower.ends_with('~')
            || [
                "credential",
                "secret",
                "password",
                "token",
                "private_key",
                "private-key",
            ]
            .iter()
            .any(|term| lower.contains(term))
            || [
                ".db", ".db3", ".sqlite", ".sqlite3", ".wal", ".shm", "-wal", "-shm", "-journal",
                ".bak", ".backup", ".dump", ".log", ".pem", ".key", ".pfx", ".p12", ".kdbx",
                ".zip", ".7z", ".rar", ".tar", ".gz", ".ttf", ".otf", ".png", ".jpg", ".jpeg",
                ".gif", ".webp", ".tif", ".tiff", ".psd", ".wav", ".mp3", ".mp4", ".mov", ".blend",
                ".fbx", ".glb", ".uasset", ".umap", ".exe", ".dll", ".pdb",
            ]
            .iter()
            .any(|suffix| lower.ends_with(suffix))
    })
}

pub(super) struct PinnedPaths {
    pub(super) paths: LocalPaths,
    _handles: Vec<File>,
}

impl LocalPaths {
    /// Paths in registration come from the native operator. Pin every ancestor for this use.
    pub(super) fn pin(&self) -> io::Result<PinnedPaths> {
        let mut handles = Vec::new();
        let mut pin_dir = |dir: &Path| -> io::Result<PathBuf> {
            let (canonical, pins) = pin_base(dir).map_err(|_| unsafe_path())?;
            if canonical.parent().is_none() {
                return Err(unsafe_path());
            }
            handles.extend(pins);
            Ok(canonical)
        };
        let worktree = pin_dir(&self.worktree)?;
        let common_dir = pin_dir(&self.common_dir)?;
        let inbox = pin_dir(&self.inbox)?;
        let exe_parent = pin_dir(self.git_exe.parent().ok_or_else(unsafe_path)?)?;
        let exe_name = self.git_exe.file_name().ok_or_else(unsafe_path)?;
        if !exe_name.eq_ignore_ascii_case("git.exe") {
            return Err(unsafe_path());
        }
        let git_exe = exe_parent.join(exe_name);
        handles.push(pin_executable(&git_exe).map_err(|_| unsafe_path())?);
        if [&worktree, &common_dir]
            .into_iter()
            .any(|root| inbox.starts_with(root) || root.starts_with(&inbox))
            || [&worktree, &common_dir, &inbox]
                .into_iter()
                .any(|root| git_exe.starts_with(root))
            || worktree.starts_with(&common_dir)
        {
            return Err(unsafe_path());
        }
        // For a linked worktree, another checkout can sit outside both registered paths.
        for ancestor in inbox.ancestors() {
            match fs::symlink_metadata(ancestor.join(".git")) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                _ => return Err(unsafe_path()),
            }
        }
        Ok(PinnedPaths {
            paths: LocalPaths {
                worktree,
                common_dir,
                git_exe,
                inbox,
            },
            _handles: handles,
        })
    }
}
