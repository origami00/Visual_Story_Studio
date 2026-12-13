"""Read-only evidence check for a finished Windows --backup exercise."""
import hashlib
import json
import sqlite3
import stat
import sys
import uuid
from contextlib import closing
from pathlib import Path

LINEAGE = json.loads(Path(__file__).with_name('development-lineage.json').read_text(encoding='utf-8'))
SCHEMA = len(LINEAGE)
DB = 'data/project.sqlite3'
IMAGE = '样本素材/校样.png'
BINARY = '样本素材/校验附件.bin'


def require(condition, message):
    if not condition:
        raise ValueError(message)


def checked(path, directory=False):
    info = path.lstat()
    require(not stat.S_ISLNK(info.st_mode) and not getattr(info, 'st_file_attributes', 0) & 0x400,
            'redirected path in exercise')
    if directory:
        require(stat.S_ISDIR(info.st_mode), 'expected directory')
    else:
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, 'expected a single-link ordinary file')
    return info.st_dev, info.st_ino


def read(path):
    identity = checked(path)
    data = path.read_bytes()
    require(checked(path) == identity, 'file identity changed during read')
    return data


def digest(data):
    return hashlib.sha256(data).hexdigest()


def inventory(root):
    directories, files, identities = [], {}, set()

    def visit(directory):
        checked(directory, True)
        for child in directory.iterdir():
            name = child.relative_to(root).as_posix()
            if stat.S_ISDIR(child.lstat().st_mode):
                directories.append(name)
                visit(child)
            else:
                identities.add(checked(child))
                data = read(child)
                files[name] = {'path': name, 'bytes': len(data), 'sha256': digest(data)}

    visit(root)
    require(len(identities) == len(files), 'repeated file identity')
    return sorted(directories), files, identities


def database(path, evidence):
    # SQLite online backup can update header counters. Compare the data and
    # schema logically across all three copies, then compare the two snapshots
    # byte for byte via their independent inventories.
    checked(path)
    with closing(sqlite3.connect(path.as_uri() + '?mode=ro&immutable=1', uri=True)) as db:
        db.execute('PRAGMA query_only=ON')
        db.execute('PRAGMA trusted_schema=OFF')
        require(db.execute('PRAGMA application_id').fetchone() == (0x56535344,), 'wrong application')
        require(db.execute('PRAGMA user_version').fetchone() == (SCHEMA,), 'wrong schema')
        applied = db.execute("SELECT version,migration_name,checksum FROM schema_migrations "
                             "WHERE execution_state='applied' ORDER BY version").fetchall()
        require([list(row) for row in applied] == LINEAGE, 'unexpected migration name or checksum')
        require(db.execute('PRAGMA integrity_check').fetchall() == [('ok',)], 'SQLite integrity failure')
        require(not db.execute('PRAGMA foreign_key_check').fetchall(), 'foreign keys failed')
        require(db.execute('SELECT id FROM projects WHERE deleted_at IS NULL').fetchall() ==
                [(evidence['registration']['projectId'],)], 'wrong project')
        rows = db.execute('SELECT b.content_json FROM document_items i JOIN content_blocks b '
                          'ON i.standalone_content_block_id=b.id AND b.owner_document_id=i.document_id '
                          'WHERE b.deleted_at IS NULL').fetchall()
        require(len(rows) == 1 and digest(json.loads(rows[0][0])['text'].encode()) == evidence['textSha256'],
                'saved chapter bytes changed')
        counts = {}
        for table, in db.execute("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name"):
            ident = '"' + table.replace('"', '""') + '"'
            counts[table] = db.execute('SELECT COUNT(*) FROM ' + ident).fetchone()[0]
        require(counts['revisions'] == evidence['versionCount'] > 0, 'version count mismatch')
        require(counts['command_receipts'] == evidence['receiptCount'] > 0, 'receipt count mismatch')
        logical = hashlib.sha256()
        for line in db.iterdump():
            value = line.encode()
            logical.update(len(value).to_bytes(8, 'little'))
            logical.update(value)
        return {'tableRows': counts, 'sqlDumpSha256': logical.hexdigest(), 'integrity': 'ok', 'foreignKeys': 0}


def child(root, name, prefix):
    require(name.startswith(prefix) and str(uuid.UUID(name[len(prefix):])) == name[len(prefix):],
            'invalid generated directory')
    path = root / name
    checked(path, True)
    return path


def verify(root):
    checked(root, True)
    require(root.resolve(strict=True) == root, 'unexpected root redirection')
    state = json.loads(read(root / 'results.json'))
    exercise = state['exercise']
    require(state['mode'] == 'backup' and str(uuid.UUID(exercise)) == exercise and
            root.name == 'vss-writing-' + exercise, 'expected an isolated backup exercise')
    require([exit_record['code'] for exit_record in state['exits']] == [0, 0, 0] and
            not state['errors'] and not state['crashes'], 'native exercise did not exit cleanly')
    evidence = state['backup']
    base = root / '已有内容'
    target = root / '副本'
    for folder in (base, target):
        checked(folder, True)
    backup = child(base, evidence['bundle'], 'vss-backup-')
    restored = child(target, evidence['restored'], 'vss-restore-')
    require({p.name for p in base.iterdir()} == {'unrelated.txt', backup.name}, 'unexpected backup output')
    require({p.name for p in target.iterdir()} == {'原有说明.txt', restored.name}, 'unexpected restore output')
    require(read(base / 'unrelated.txt') == b'must remain unchanged' and
            read(target / '原有说明.txt') == '保留原有内容。'.encode(), 'sentinel changed')
    damaged = root / '校验失败样本'
    for bundle in (backup, restored, damaged):
        checked(bundle, True)
        require({p.name for p in bundle.iterdir()} == {'backup.json', 'project'}, 'unexpected bundle layout')
        require(digest(read(bundle / 'backup.json')) == evidence['manifestSha256'], 'index bytes changed')
    index = json.loads(read(backup / 'backup.json'))
    require(index['format'] == 'vss.development.preservation.v1' and index['schema'] == SCHEMA and
            index['projectId'] == evidence['registration']['projectId'] and
            backup.name == 'vss-backup-' + index['id'], 'bundle identity mismatch')
    source = root / '中文测试 01'
    roots = [source, backup / 'project', restored / 'project', damaged / 'project']
    inventories = [inventory(folder) for folder in roots]
    seen = set()
    for directories, files, identities in inventories:
        require(not seen.intersection(identities), 'payloads share a file identity')
        seen.update(identities)
        require(directories == index['directories'] and '样本素材/空目录' in directories, 'directory set changed')
        require(sorted(files) == [f['path'] for f in index['files']], 'file set changed')
        require(files[IMAGE]['sha256'] == evidence['pngSha256'], 'image changed')
    require(digest(read(root / 'backup-01-editor.png')) == evidence['pngSha256'], 'editor PNG mismatch')
    originals, snapshots, copies, altered = [item[1] for item in inventories]
    require([snapshots[name] for name in sorted(snapshots)] == index['files'], 'manifest bytes or hash mismatch')
    require(snapshots == copies, 'restored bytes differ from snapshot')
    require(all(originals[name] == snapshots[name] for name in originals if name != DB),
            'non-SQLite source file changed')
    require(originals[DB]['sha256'] == evidence['sourceSha256'], 'original SQLite bytes changed')
    require(snapshots[DB]['sha256'] == evidence['snapshotSha256'], 'snapshot SQLite bytes changed')
    require([name for name in snapshots if snapshots[name] != altered[name]] == [BINARY],
            'expected one damaged test attachment')
    damaged_data = bytearray(read(damaged / 'project' / BINARY))
    damaged_data[0] ^= 1
    require(digest(damaged_data) == snapshots[BINARY]['sha256'], 'unexpected corruption beyond the injected bit')
    databases = [database(folder / DB, evidence) for folder in roots[:3]]
    require(databases[0] == databases[1] == databases[2], 'SQLite schema or data changed')
    return {
        'schema': 1, 'exercise': exercise, 'complete': True, 'exeSha256': state['exeSha256'],
        'projectId': index['projectId'], 'backupId': index['id'], 'restored': restored.name,
        'sourceSqliteSha256': originals[DB]['sha256'], 'snapshotSqliteSha256': snapshots[DB]['sha256'],
        'restoredSqliteSha256': copies[DB]['sha256'], 'pngSha256': snapshots[IMAGE]['sha256'],
        'manifestSha256': evidence['manifestSha256'], 'directories': index['directories'], 'files': index['files'],
        'sqlite': databases[0], 'corruptedAttachment': BINARY,
    }


if __name__ == '__main__':
    if len(sys.argv) != 2:
        raise SystemExit('Usage: python -X utf8 -I -B tests/verify-backup.py <vss-writing-UUID>')
    try:
        print(json.dumps(verify(Path(sys.argv[1]).absolute()), ensure_ascii=False, indent=2))
    except (ValueError, OSError, KeyError, IndexError, TypeError, sqlite3.Error) as error:
        print(json.dumps({'complete': False, 'error': str(error)}, ensure_ascii=False), file=sys.stderr)
        raise SystemExit(1) from None
