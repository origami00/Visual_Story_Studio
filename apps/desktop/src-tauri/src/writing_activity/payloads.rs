//! A bounded, data-only reader for one activity snapshot. It never stores a
//! verification verdict and cannot be reused for a different connection/scope.
use rusqlite::{CachedStatement, Connection, params};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

type Raw = (String, String);
const INVALID: &str = "HISTORY_INVALID";
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_ENTRIES: usize = 1024;

pub(crate) struct Payloads<'db> {
    db: &'db Connection,
    project: String,
    document: String,
    statement: RefCell<CachedStatement<'db>>,
    entries: RefCell<HashMap<String, Rc<Raw>>>,
    bytes: Cell<usize>,
    max_bytes: usize,
    max_entries: usize,
}

impl<'db> Payloads<'db> {
    pub(crate) fn new(db: &'db Connection, project: &str, document: &str) -> Result<Self, String> {
        Self::with_limits(db, project, document, MAX_BYTES, MAX_ENTRIES)
    }

    fn with_limits(
        db: &'db Connection,
        project: &str,
        document: &str,
        max_bytes: usize,
        max_entries: usize,
    ) -> Result<Self, String> {
        // report() supplies the live SQLite transaction. Do not allow this
        // reader to outlive that snapshot or silently operate in autocommit.
        if db.is_autocommit() || !crate::ids::valid_id(project) || !crate::ids::valid_id(document) {
            return Err(INVALID.into());
        }
        Ok(Self {
            db, project: project.into(), document: document.into(),
            statement: RefCell::new(db.prepare_cached(
                "SELECT operation_data_json, inverse_data_json FROM edit_operations WHERE id=?1 AND project_id=?2 AND environment_id='development' AND target_type='document' AND target_id=?3"
            ).map_err(crate::save::sql_error)?),
            entries: RefCell::new(HashMap::new()), bytes: Cell::new(0), max_bytes, max_entries,
        })
    }

    pub(crate) fn read(
        &self,
        db: &Connection,
        project: &str,
        document: &str,
        operation: &str,
    ) -> Result<Rc<Raw>, String> {
        if !std::ptr::eq(db, self.db)
            || db.is_autocommit()
            || project != self.project
            || document != self.document
            || !crate::ids::valid_id(operation)
        {
            return Err(INVALID.into());
        }
        if let Some(value) = self.entries.borrow().get(operation) {
            return Ok(Rc::clone(value));
        }
        let raw: Raw = self
            .statement
            .borrow_mut()
            .query_row(params![operation, project, document], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(crate::save::sql_error)?;
        // Account for the strings, key and fixed entry overhead. The separate
        // entry cap bounds map allocation even for very small JSON records.
        // Oversized evidence is still read/verified; it is simply not retained.
        let cost = raw
            .0
            .len()
            .checked_add(raw.1.len())
            .and_then(|n| n.checked_add(operation.len() + 128));
        let next = cost.and_then(|n| self.bytes.get().checked_add(n));
        let raw = Rc::new(raw);
        let has_room = self.entries.borrow().len() < self.max_entries;
        if let Some(next) = next.filter(|n| *n <= self.max_bytes)
            && has_room
        {
            self.entries
                .borrow_mut()
                .insert(operation.into(), Rc::clone(&raw));
            self.bytes.set(next);
        }
        Ok(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Connection, String, String, String, String) {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE edit_operations(id TEXT PRIMARY KEY,project_id TEXT,environment_id TEXT,target_type TEXT,target_id TEXT,operation_data_json TEXT,inverse_data_json TEXT);").unwrap();
        let id = || crate::ids::new_id().unwrap();
        let (project, document, first, second) = (id(), id(), id(), id());
        for operation in [&first, &second] {
            db.execute("INSERT INTO edit_operations VALUES(?1,?2,'development','document',?3,'{\"insert\":\"𠮷\"}','{\"insert\":\"\"}')",params![operation,project,document]).unwrap();
        }
        db.execute_batch("BEGIN").unwrap();
        (db, project, document, first, second)
    }
    #[test]
    fn bounded_reader_shares_only_admitted_exact_scope_evidence() {
        let (db, project, document, first, second) = fixture();
        let cache = Payloads::with_limits(&db, &project, &document, 1024, 1).unwrap();
        let a = cache.read(&db, &project, &document, &first).unwrap();
        assert!(Rc::ptr_eq(
            &a,
            &cache.read(&db, &project, &document, &first).unwrap()
        ));
        let b = cache.read(&db, &project, &document, &second).unwrap();
        let again = cache.read(&db, &project, &document, &second).unwrap();
        assert_eq!(b, again);
        assert!(!Rc::ptr_eq(&b, &again));
        assert_eq!(cache.entries.borrow().len(), 1);
        assert!(
            cache
                .read(&db, &crate::ids::new_id().unwrap(), &document, &first)
                .is_err()
        );
        assert!(
            cache
                .read(&db, &project, &crate::ids::new_id().unwrap(), &first)
                .is_err()
        );
        let other = Connection::open_in_memory().unwrap();
        other.execute_batch("BEGIN").unwrap();
        assert!(cache.read(&other, &project, &document, &first).is_err());
        assert!(
            cache
                .read(&db, &project, &document, &crate::ids::new_id().unwrap())
                .is_err()
        );
        assert_eq!(cache.entries.borrow().len(), 1);
    }
    #[test]
    fn byte_limit_falls_back_and_next_snapshot_reads_current_bytes() {
        let (db, project, document, first, _) = fixture();
        {
            let cache = Payloads::with_limits(&db, &project, &document, 1, 1024).unwrap();
            let a = cache.read(&db, &project, &document, &first).unwrap();
            let b = cache.read(&db, &project, &document, &first).unwrap();
            assert_eq!(a, b);
            assert!(!Rc::ptr_eq(&a, &b));
            assert_eq!(cache.bytes.get(), 0);
            assert!(cache.entries.borrow().is_empty());
        }
        db.execute_batch("COMMIT").unwrap();
        assert!(Payloads::new(&db, &project, &document).is_err());
        db.execute(
            "UPDATE edit_operations SET operation_data_json='damaged' WHERE id=?1",
            [&first],
        )
        .unwrap();
        db.execute_batch("BEGIN").unwrap();
        let cache = Payloads::new(&db, &project, &document).unwrap();
        assert_eq!(
            cache.read(&db, &project, &document, &first).unwrap().0,
            "damaged"
        );
    }
}
