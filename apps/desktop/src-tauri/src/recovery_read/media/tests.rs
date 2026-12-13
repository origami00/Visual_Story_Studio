use super::*;
use flate2::{Compression, write::ZlibEncoder};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use std::{io::Write, path::Path};

pub(crate) fn color_png(rgb: [u8; 3]) -> Vec<u8> {
    fn append(output: &mut Vec<u8>, tag: &[u8; 4], bytes: &[u8]) {
        output.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        output.extend_from_slice(tag);
        output.extend_from_slice(bytes);
        let checksum = crc32fast::hash(&output[output.len() - bytes.len() - 4..]);
        output.extend_from_slice(&checksum.to_be_bytes());
    }
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    append(&mut png, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
    let mut stream = ZlibEncoder::new(Vec::new(), Compression::default());
    stream.write_all(&[0, rgb[0], rgb[1], rgb[2]]).unwrap();
    append(&mut png, b"IDAT", &stream.finish().unwrap());
    append(&mut png, b"IEND", &[]);
    png
}

fn id() -> String {
    ids::new_id().unwrap()
}

fn readonly(path: &Path) -> Connection {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
        .unwrap();
    db
}

fn file_row(db: &Connection, project: &str, bytes: &[u8]) -> (String, String) {
    let id = id();
    let hash = format!("{:x}", Sha256::digest(bytes));
    db.execute("INSERT INTO assets(id,project_id,asset_type,file_name,relative_path,mime_type,file_size,hash,
        availability_status,created_at,updated_at) VALUES(?1,?2,'image','合成.png',?3,'image/png',?4,?5,'available',1,1)",
        params![id,project,format!("assets/{id}.png"),bytes.len() as i64,hash]).unwrap();
    (id, hash)
}

fn version(db: &Connection, project: &str, asset: &str, file: &str, number: i64) -> String {
    let version = id();
    db.execute("INSERT INTO asset_library_versions(id,asset_id,project_id,file_asset_id,version_no,source_name,created_at)
        VALUES(?1,?2,?3,?4,?5,'合成.png',1)",params![version,asset,project,file,number]).unwrap();
    version
}

#[test]
fn physically_readonly_catalog_pages_exact_same_name_versions_and_rejects_mismatched_identity() {
    let (db, project) = crate::studio_tests::migrated_memory();
    let (red, green) = (color_png([255, 0, 0]), color_png([0, 255, 0]));
    let mut anchor = None;
    for _ in 0..65 {
        let (asset, hash) = file_row(&db, &project, &red);
        db.execute("INSERT INTO asset_library_items(asset_id,project_id,title,created_at,updated_at) VALUES(?1,?2,'合成.png',1,1)",params![asset,project]).unwrap();
        let old = version(&db, &project, &asset, &asset, 1);
        if anchor.is_none() {
            let (new_file, new_hash) = file_row(&db, &project, &green);
            let current = version(&db, &project, &asset, &new_file, 2);
            anchor = Some((asset, old, hash, current, new_hash));
        }
    }
    let (asset, first, old_hash, second, new_hash) = anchor.unwrap();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("copy.sqlite3");
    db.backup(
        rusqlite::MAIN_DB,
        &path,
        None::<fn(rusqlite::backup::Progress)>,
    )
    .unwrap();
    assert!(Reader::new(&db, &project).is_err());
    drop(db);
    let db = readonly(&path);
    let reader = Reader::new(&db, &project).unwrap();
    let a = reader.media(None).unwrap();
    assert_eq!(a.items.len(), LIMIT);
    let b = reader.media(a.next_after.as_deref()).unwrap();
    assert_eq!(b.items.len(), 2);
    assert!(b.next_after.is_none());
    assert!(
        a.items
            .into_iter()
            .chain(b.items)
            .map(|row| row.cursor)
            .is_sorted()
    );
    assert_eq!(reader.media(Some(&id())).err().as_deref(), Some(STALE));

    let target = Target::Version {
        asset_id: asset.clone(),
        version_id: first.clone(),
    };
    let old = reader
        .media_file(&Selection {
            target: target.clone(),
            expected_sha256: old_hash,
        })
        .unwrap();
    let new = reader
        .media_file(&Selection {
            target: Target::Version {
                asset_id: asset.clone(),
                version_id: second,
            },
            expected_sha256: new_hash.clone(),
        })
        .unwrap();
    assert_eq!(old.entry.title, new.entry.title);
    assert_eq!(old.entry.source_name, new.entry.source_name);
    assert_eq!((old.entry.version, new.entry.version), (Some(1), Some(2)));
    assert_ne!(old.relative, new.relative);
    assert_ne!(old.entry.sha256, new.entry.sha256);
    assert_eq!(
        reader
            .media_file(&Selection {
                target,
                expected_sha256: new_hash
            })
            .err()
            .as_deref(),
        Some(STALE)
    );
    let other = Target::Version {
        asset_id: id(),
        version_id: first,
    };
    assert_eq!(
        reader
            .media_file(&Selection {
                target: other,
                expected_sha256: old.entry.sha256
            })
            .err()
            .as_deref(),
        Some(STALE)
    );
    let image = asset_library::static_raster_payload("image/png", &red).unwrap();
    assert_eq!((image.0, image.1), (1, 1));
    assert_ne!(
        image.2,
        asset_library::static_raster_payload("image/png", &green)
            .unwrap()
            .2
    );
    assert!(asset_library::static_raster_payload("image/svg+xml", &red).is_err());
    assert!(asset_library::static_raster_payload("image/png", &green[..24]).is_err());
}

#[test]
fn schema004_empty_and_schema005_inventory_does_not_invent_a_version() {
    use vss_migration_runner::{ErrorCode, MigrationError, desktop_development};
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join("data")).unwrap();
    let path = temp.path().join("data/project.sqlite3");
    let project = id();
    crate::bootstrap::initialize(temp.path(), &path, &project, "旧版素材合成").unwrap();
    let ctx = crate::bootstrap::context(temp.path(), &path, &project).unwrap();
    let probe = readonly(&path);
    assert!(
        Reader::new(&probe, &project)
            .unwrap()
            .media(None)
            .unwrap()
            .items
            .is_empty()
    );
    assert!(
        desktop_development::migrate(&ctx, || {
            let version: i64 = probe
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            if version == 5 {
                return Err(MigrationError {
                    code: ErrorCode::ProjectBusy,
                    detail: "stop fixture at 005".into(),
                    scope_violations: vec![],
                    backup: None,
                    backup_version: None,
                    last_confirmed_version: None,
                });
            }
            Ok(())
        })
        .is_err()
    );
    drop(probe);
    assert_eq!(
        desktop_development::verify(&ctx, || Ok(()))
            .unwrap()
            .version,
        5
    );
    let write = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    write.pragma_update(None, "foreign_keys", true).unwrap();
    let (asset, hash) = file_row(&write, &project, &color_png([0, 0, 255]));
    drop(write);
    let db = readonly(&path);
    let reader = Reader::new(&db, &project).unwrap();
    let catalog = reader.media(None).unwrap();
    assert_eq!(catalog.items.len(), 1);
    let entry = &catalog.items[0];
    assert_eq!(
        entry.target,
        Target::Inventory {
            asset_id: asset.clone()
        }
    );
    assert_eq!(entry.version, None);
    assert_eq!(
        reader
            .media_file(&Selection {
                target: entry.target.clone(),
                expected_sha256: hash.clone()
            })
            .unwrap()
            .entry
            .sha256,
        hash
    );
    assert_eq!(
        reader
            .media_file(&Selection {
                target: Target::Version {
                    asset_id: asset.clone(),
                    version_id: asset
                },
                expected_sha256: hash
            })
            .err()
            .as_deref(),
        Some(STALE)
    );
}
