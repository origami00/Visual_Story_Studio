//! Ephemeral, bounded projections. A cancelled request cannot publish a cache;
//! cancellation purges already captured snippets for that request as well.
use super::*;
use rusqlite::InterruptHandle;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
};
const TTL: Duration = Duration::from_secs(180);
const MAX_SNAPSHOTS: usize = 4;
struct Job {
    project: String,
    flag: Arc<AtomicBool>,
    interrupt: Option<Arc<InterruptHandle>>,
}
struct Entry {
    created: Instant,
    data: Arc<Captured>,
}
#[derive(Default)]
struct Inner {
    jobs: HashMap<String, Job>,
    cache: VecDeque<Entry>,
    cancelled: VecDeque<(String, String, Instant)>,
}
#[derive(Clone, Default)]
pub(crate) struct SearchState(Arc<Mutex<Inner>>);
fn lock_error() -> String {
    "搜索服务暂时不可用，请重新搜索。".into()
}
fn prune(inner: &mut Inner) {
    inner.cache.retain(|e| {
        let live = e.created.elapsed() < TTL;
        if !live {
            e.data.cancelled.store(true, Ordering::Release);
        }
        live
    });
    inner.cancelled.retain(|(_, _, at)| at.elapsed() < TTL);
}
pub(crate) struct Ticket {
    state: SearchState,
    pub id: String,
    pub flag: Arc<AtomicBool>,
    cancel_on_drop: bool,
}
impl Drop for Ticket {
    fn drop(&mut self) {
        let Ok(mut state) = self.state.0.lock() else {
            return;
        };
        let Some(job) = state.jobs.remove(&self.id) else {
            return;
        };
        if self.cancel_on_drop {
            job.flag.store(true, Ordering::Release);
        }
    }
}
pub(crate) struct ConnectionGuard {
    state: SearchState,
    id: String,
}
impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        let Ok(mut state) = self.state.0.lock() else {
            return;
        };
        let Some(job) = state.jobs.get_mut(&self.id) else {
            return;
        };
        job.interrupt = None;
    }
}
impl SearchState {
    pub(crate) fn clear(&self) -> Result<(), String> {
        let mut inner = self.0.lock().map_err(|_| lock_error())?;
        for entry in &inner.cache {
            entry.data.cancelled.store(true, Ordering::Release);
        }
        inner.cache.clear();
        for job in inner.jobs.values() {
            job.flag.store(true, Ordering::Release);
            if let Some(handle) = &job.interrupt {
                handle.interrupt();
            }
        }
        Ok(())
    }
    pub(crate) fn begin(&self, project: &str, id: &str) -> Result<Ticket, String> {
        if !ids::valid_id(project) || !ids::valid_id(id) {
            return Err(INVALID.into());
        }
        let mut inner = self.0.lock().map_err(|_| lock_error())?;
        prune(&mut inner);
        // Opening another project must not retain the previous project's text.
        inner.cache.retain(|e| {
            let keep = e.data.query.project_id == project;
            if !keep {
                e.data.cancelled.store(true, Ordering::Release);
            }
            keep
        });
        for job in inner.jobs.values().filter(|j| j.project != project) {
            job.flag.store(true, Ordering::Release);
            if let Some(handle) = &job.interrupt {
                handle.interrupt();
            }
        }
        if inner.jobs.len() >= 4 || inner.jobs.contains_key(id) {
            return Err("搜索任务仍在运行，请先取消。".into());
        }
        if inner
            .cancelled
            .iter()
            .any(|(p, key, _)| p == project && key == id)
        {
            return Err(CANCELLED.into());
        }
        let flag = Arc::new(AtomicBool::new(false));
        inner.jobs.insert(
            id.into(),
            Job {
                project: project.into(),
                flag: flag.clone(),
                interrupt: None,
            },
        );
        Ok(Ticket {
            state: self.clone(),
            id: id.into(),
            flag,
            cancel_on_drop: true,
        })
    }
    pub(crate) fn attach(
        &self,
        ticket: &Ticket,
        db: &Connection,
    ) -> Result<ConnectionGuard, String> {
        let mut inner = self.0.lock().map_err(|_| lock_error())?;
        let job = inner.jobs.get_mut(&ticket.id).ok_or(CANCELLED)?;
        check(&job.flag)?;
        job.interrupt = Some(Arc::new(db.get_interrupt_handle()));
        Ok(ConnectionGuard {
            state: self.clone(),
            id: ticket.id.clone(),
        })
    }
    /// Attach every read of captured evidence as well as the initial capture.
    /// Cancel/release can interrupt a long path check without the Store mutex.
    pub(crate) fn reader(
        &self,
        data: &Captured,
        db: &Connection,
    ) -> Result<(Ticket, ConnectionGuard), String> {
        let ticket = {
            let mut inner = self.0.lock().map_err(|_| lock_error())?;
            check(&data.cancelled)?;
            if inner.jobs.contains_key(&data.query.request_id) {
                return Err("搜索读取仍在进行。".into());
            }
            inner.jobs.insert(
                data.query.request_id.clone(),
                Job {
                    project: data.query.project_id.clone(),
                    flag: data.cancelled.clone(),
                    interrupt: None,
                },
            );
            Ticket {
                state: self.clone(),
                id: data.query.request_id.clone(),
                flag: data.cancelled.clone(),
                cancel_on_drop: false,
            }
        };
        let guard = self.attach(&ticket, db)?;
        Ok((ticket, guard))
    }
    pub(crate) fn publish(&self, ticket: &Ticket, data: Captured) -> Result<Page, String> {
        let mut inner = self.0.lock().map_err(|_| lock_error())?;
        prune(&mut inner);
        let job = inner.jobs.get(&ticket.id).ok_or(CANCELLED)?;
        check(&job.flag)?;
        if job.project != data.query.project_id || ticket.id != data.query.request_id {
            return Err(INVALID.into());
        }
        let first = data.page(0)?;
        while inner.cache.len() >= MAX_SNAPSHOTS {
            if let Some(entry) = inner.cache.pop_front() {
                entry.data.cancelled.store(true, Ordering::Release);
            }
        }
        inner.cache.push_back(Entry {
            created: Instant::now(),
            data: Arc::new(data),
        });
        Ok(first)
    }
    pub(crate) fn get(&self, project: &str, token: &str) -> Result<Arc<Captured>, String> {
        if !ids::valid_id(project) || !ids::valid_id(token) {
            return Err(INVALID.into());
        }
        let mut inner = self.0.lock().map_err(|_| lock_error())?;
        prune(&mut inner);
        inner
            .cache
            .iter()
            .find(|e| e.data.query.project_id == project && e.data.token == token)
            .map(|e| e.data.clone())
            .ok_or_else(|| "搜索结果已释放，请重新搜索。".into())
    }
    pub(crate) fn cancel(&self, project: &str, id: &str) -> Result<bool, String> {
        if !ids::valid_id(project) || !ids::valid_id(id) {
            return Err(INVALID.into());
        }
        let mut inner = self.0.lock().map_err(|_| lock_error())?;
        prune(&mut inner);
        let before = inner.cache.len();
        inner.cache.retain(|e| {
            let keep = e.data.query.project_id != project || e.data.query.request_id != id;
            if !keep {
                e.data.cancelled.store(true, Ordering::Release);
            }
            keep
        });
        let mut cancelled = before != inner.cache.len();
        if let Some(job) = inner.jobs.get(id).filter(|j| j.project == project) {
            job.flag.store(true, Ordering::Release);
            // Kept under this mutex. The connection guard cannot detach and
            // release the Desktop lock while an interrupt is still pending.
            if let Some(handle) = &job.interrupt {
                handle.interrupt();
            }
            cancelled = true;
        }
        while inner.cancelled.len() >= 32 {
            inner.cancelled.pop_front();
        }
        inner
            .cancelled
            .push_back((project.into(), id.into(), Instant::now()));
        Ok(cancelled)
    }
    pub(crate) fn release(&self, project: &str, token: &str) -> Result<(), String> {
        if !ids::valid_id(project) || !ids::valid_id(token) {
            return Err(INVALID.into());
        }
        let mut inner = self.0.lock().map_err(|_| lock_error())?;
        let mut request = None;
        inner.cache.retain(|e| {
            let keep = e.data.query.project_id != project || e.data.token != token;
            if !keep {
                e.data.cancelled.store(true, Ordering::Release);
                request = Some(e.data.query.request_id.clone());
            }
            keep
        });
        if let Some(job) = request.and_then(|id| inner.jobs.get(&id)) {
            job.flag.store(true, Ordering::Release);
            if let Some(handle) = &job.interrupt {
                handle.interrupt();
            }
        }

        Ok(())
    }
}
#[cfg(test)]
impl SearchState {
    pub(super) fn cached(&self) -> usize {
        self.0.lock().unwrap().cache.len()
    }
}
