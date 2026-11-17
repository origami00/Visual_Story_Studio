use std::io::{Read, Seek, SeekFrom};
use std::os::windows::ffi::OsStrExt;

use rusqlite::{Connection, OpenFlags, config::DbConfig};
use sha2::{Digest, Sha256};

use super::super::*;
use crate::backup;

const SIDECARS: [&str; 3] = ["-wal", "-shm", "-journal"];
const RECOVERY: ErrorCode = ErrorCode::DatabaseRecoveryRequired;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SourceEvidence {
    path: PathBuf,
    parent: FileId,
    acquired_at: i64,
    files: Vec<Option<FileEvidence>>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileEvidence {
    id: FileId,
    bytes: u64,
    sha256: String,
}

impl SourceEvidence {
    pub(super) fn validate(&self) -> Result<()> {
        let [Some(database), wal, shm, journal] = self.files.as_slice() else {
            return Err(invalid("D4 does not have a complete source file inventory"));
        };
        if self.acquired_at <= 0
            || !self.path.is_absolute()
            || database.bytes < 100
            || wal.is_some() != shm.is_some()
            || (wal.is_some() && journal.is_some())
            || self.files.iter().flatten().any(|file| {
                file.id.volume_serial != self.parent.volume_serial
                    || !super::valid_digest(&file.sha256)
            })
        {
            return Err(invalid("D4 source file evidence is inconsistent"));
        }
        Ok(())
    }
}

pub(in crate::windows_host) struct OfflineSource {
    parents: Vec<Pin>,
    files: Vec<Option<Pin>>,
    path: PathBuf,
    acquired_at: i64,
}

impl OfflineSource {
    pub(super) fn open(host: &WindowsProjectHost, source: &Path) -> Result<Self> {
        let encoded: Vec<u16> = source.as_os_str().encode_wide().collect();
        if encoded.contains(&0)
            || encoded
                .split(|&c| matches!(c, 47 | 92))
                .any(|segment| segment == [46] || segment == [46, 46])
            || encoded.last().is_some_and(|c| matches!(c, 47 | 92))
        {
            return Err(invalid("D4 source contains a non-canonical path segment"));
        }
        let parent = source
            .parent()
            .ok_or_else(|| invalid("D4 source path has no parent"))?;
        let name = source
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| {
                !name.ends_with(['.', ' '])
                    && !name.chars().any(|c| c.is_control() || ":/\\?".contains(c))
                    && !name.eq_ignore_ascii_case(DESCRIPTOR)
            })
            .ok_or_else(|| invalid("D4 source path must name an ordinary Unicode database file"))?;
        let (canonical, parents) = native_files::pin_known_parent(parent, &host.owner)?;
        for pin in &parents {
            if host.install_root.as_deref() == Some(pin.path()) {
                return Err(invalid("D4 source is within the application installation"));
            }
            if pin.id == host.family.id
                || pin.path().file_name().is_some_and(|part| {
                    part.eq_ignore_ascii_case("VisualStoryStudio")
                        || part.eq_ignore_ascii_case("com.visualstorystudio.desktop.production")
                        || part.eq_ignore_ascii_case("com.visualstorystudio.desktop.staging")
                        || part.eq_ignore_ascii_case("com.visualstorystudio.desktop.development")
                })
            {
                return Err(invalid("D4 source is within recognized product storage"));
            }
        }
        // Also reject recognizable packages outside the original product root.
        for pin in parents.iter().skip(1) {
            require_unmanaged_directory(pin.path())?;
        }
        let path = canonical.join(name);
        let mut files = vec![Some(Pin::offline_file(&path, &host.owner)?)];
        for suffix in SIDECARS {
            let path = with_suffix(&path, suffix);
            files.push(if absent(&path)? {
                None
            } else {
                Some(Pin::offline_file(&path, &host.owner)?)
            });
        }
        let parent = parents.last().expect("pinned source parent");
        if files
            .iter()
            .flatten()
            .any(|file| file.id.volume_serial != parent.id.volume_serial)
        {
            return Err(invalid(
                "D4 file inventory crosses the pinned source volume",
            ));
        }
        Ok(Self {
            parents,
            files,
            path,
            acquired_at: timestamp()?,
        })
    }

    pub(super) fn evidence(&self, owner: &str) -> Result<SourceEvidence> {
        let parent = self.parents.last().expect("pinned source parent");
        parent.revalidate(true, owner)?;
        for pin in self.parents.iter().skip(1) {
            require_unmanaged_directory(pin.path())?;
        }
        let mut files = Vec::new();
        for (suffix, pin) in [""].into_iter().chain(SIDECARS).zip(&self.files) {
            let path = with_suffix(&self.path, suffix);
            let value = match pin {
                Some(pin) => {
                    pin.revalidate(false, owner)?;
                    let mut reader = pin.offline_reader()?;
                    let mut digest = Sha256::new();
                    let bytes = std::io::copy(&mut reader, &mut digest).code(PATH)?;
                    if bytes != reader.metadata().code(PATH)?.len() {
                        return Err(invalid("D4 source length changed while pinned"));
                    }
                    Some(FileEvidence {
                        id: pin.id,
                        bytes,
                        sha256: format!("{:x}", digest.finalize()),
                    })
                }
                None => {
                    if !absent(&path)? {
                        return Err(invalid("D4 source sidecar inventory changed while pinned"));
                    }
                    None
                }
            };
            files.push(value);
        }
        let evidence = SourceEvidence {
            path: self.path.clone(),
            parent: parent.id,
            acquired_at: self.acquired_at,
            files,
        };
        evidence.validate()?;
        Ok(evidence)
    }

    pub(super) fn snapshot(&self, scratch: &Path, evidence: &SourceEvidence) -> Result<PathBuf> {
        let db = scratch.join("source.sqlite3");
        let [Some(database), wal, _, journal] = self.files.as_slice() else {
            return Err(invalid("D4 source inventory is incomplete"));
        };
        let mut header = [0; 100];
        database
            .offline_reader()?
            .read_exact(&mut header)
            .code(RECOVERY)?;
        if &header[..16] != b"SQLite format 3\0" {
            return Err(MigrationError::new(
                RECOVERY,
                "D4 source is not a SQLite database",
            ));
        }
        if header[60..64] != [0; 4] || header[68..72] != [0; 4] {
            return Err(invalid(
                "D4 source file header is already versioned or application-bound",
            ));
        }
        match ([header[18], header[19]], wal, journal) {
            ([1, 1], None, None) => (),
            ([1, 1], None, Some(journal)) => verify_cold_journal(journal)?,
            ([2, 2], Some(_), None) => (),
            _ => {
                return Err(MigrationError::new(
                    RECOVERY,
                    "unconfirmed D4 SQLite journal state",
                ));
            }
        }
        copy_verified(
            database,
            &db,
            evidence.files[0].as_ref().expect("database evidence"),
        )?;
        if let Some(wal) = wal {
            let wal_path = with_suffix(&db, "-wal");
            let frames = committed_wal_frames(wal, &header)?;
            copy_verified(
                wal,
                &wal_path,
                evidence.files[1].as_ref().expect("WAL evidence"),
            )?;
            consolidate_wal(&db, frames)?;
        }
        Ok(db)
    }
}

fn require_unmanaged_directory(path: &Path) -> Result<()> {
    for name in [DESCRIPTOR, PROJECT_LOCK, REGISTRY, REGISTRY_LOCK] {
        if !absent(&path.join(name))? {
            return Err(invalid(
                "D4 source is within a recognizable managed directory",
            ));
        }
    }
    Ok(())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn verify_cold_journal(pin: &Pin) -> Result<()> {
    // PERSIST invalidates the complete rollback header before it releases the
    // DB writer. Copy the authoritative database only after proving that
    // there is no recoverable journal header. Preserve the sidecar in place.
    let mut header = [0; 28];
    pin.offline_reader()?
        .read_exact(&mut header)
        .code(RECOVERY)?;
    if header != [0; 28] {
        return Err(MigrationError::new(
            RECOVERY,
            "D4 source rollback journal is not confirmed cold",
        ));
    }
    Ok(())
}

fn copy_verified(pin: &Pin, path: &Path, evidence: &FileEvidence) -> Result<()> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .code(PATH)?;
    let bytes = std::io::copy(&mut pin.offline_reader()?, &mut file).code(PATH)?;
    drop(file);
    if bytes != evidence.bytes || backup::digest_file(path)? != evidence.sha256 {
        return Err(invalid("D4 private copy differs from pinned source bytes"));
    }
    Ok(())
}

fn committed_wal_frames(pin: &Pin, db_header: &[u8; 100]) -> Result<i64> {
    let mut file = pin.offline_reader()?;
    let bytes = file.metadata().code(PATH)?.len();
    let mut header = [0; 32];
    file.read_exact(&mut header).code(RECOVERY)?;
    let magic = u32::from_be_bytes(header[..4].try_into().expect("four bytes"));
    let version = u32::from_be_bytes(header[4..8].try_into().expect("four bytes"));
    let page = u32::from_be_bytes(header[8..12].try_into().expect("four bytes"));
    let db_page = match u16::from_be_bytes([db_header[16], db_header[17]]) {
        1 => 65536,
        size => u32::from(size),
    };
    if !matches!(magic, 0x377f_0682 | 0x377f_0683)
        || version != 3_007_000
        || !(512..=65536).contains(&page)
        || !page.is_power_of_two()
        || page != db_page
    {
        return Err(MigrationError::new(
            RECOVERY,
            "D4 WAL header is unconfirmed",
        ));
    }
    let frame = u64::from(page) + 24;
    let payload = bytes - 32;
    if payload == 0 || !payload.is_multiple_of(frame) {
        return Err(MigrationError::new(
            RECOVERY,
            "D4 WAL frame inventory is incomplete",
        ));
    }
    let mut commit_size = [0; 4];
    file.seek(SeekFrom::Start(bytes - frame + 4))
        .code(RECOVERY)?;
    file.read_exact(&mut commit_size).code(RECOVERY)?;
    if commit_size == [0; 4] {
        return Err(MigrationError::new(
            RECOVERY,
            "D4 WAL final frame is not a commit",
        ));
    }
    i64::try_from(payload / frame).code(RECOVERY)
}

fn consolidate_wal(path: &Path, frames: i64) -> Result<()> {
    // Never reuse source SHM. SQLite rebuilds its local index from the copied
    // WAL, validating salts and checksums. Match every physical frame against
    // SQLite's committed WAL and successful scratch checkpoint.
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).code(RECOVERY)?;
    configure_scratch(&db)?;
    let checkpoint: (i64, i64, i64) = db
        .query_row("PRAGMA wal_checkpoint(FULL)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .code(RECOVERY)?;
    if checkpoint != (0, frames, frames) {
        return Err(MigrationError::new(
            RECOVERY,
            format!(
                "D4 WAL checkpoint {checkpoint:?} did not confirm all {frames} physical frames"
            ),
        ));
    }
    let mode: String = db
        .query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))
        .code(RECOVERY)?;
    if mode != "delete" {
        return Err(MigrationError::new(
            RECOVERY,
            "D4 scratch did not consolidate WAL",
        ));
    }
    db.close().map_err(|(_, error)| error).code(RECOVERY)?;
    native_files::require_no_sidecars(path)
}

pub(super) fn connect_snapshot(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .code(SQL)?;
    configure_scratch(&db)?;
    db.pragma_update(None, "query_only", true).code(SQL)?;
    Ok(db)
}

fn configure_scratch(db: &Connection) -> Result<()> {
    for config in [
        DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA,
        DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER,
        DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW,
    ] {
        db.set_db_config(config, false).code(SQL)?;
    }
    // The bundled connection starts with extension loading disabled and this
    // crate does not enable it.
    Ok(())
}
