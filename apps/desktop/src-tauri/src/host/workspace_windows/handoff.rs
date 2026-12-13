//! Native creation, visibility and actual content delivery are distinct events.
//! A replacement may retire its predecessors only after *every* auxiliary view
//! has acknowledged its own most recent delivery from React's commit phase.
use super::*;

const TIMEOUT: &str = "辅助窗口未按时显示指定章节，已保留原窗口。";
const CHANGED: &str = "辅助窗口的章节或修订已变化，已保留原窗口。请刷新后重试。";

#[derive(Clone)]
pub(super) enum Stage {
    Created,
    Delivered {
        token: String,
        revision: i64,
        ready: bool,
    },
    Active,
}

impl Stage {
    pub(super) fn active(&self) -> Result<(), String> {
        matches!(self, Self::Active)
            .then_some(())
            .ok_or_else(|| DENIED.into())
    }

    fn confirmed(&self) -> Option<i64> {
        if let Self::Delivered {
            ready: true,
            revision,
            ..
        } = self
        {
            Some(*revision)
        } else {
            None
        }
    }
}

impl WorkspaceWindows {
    pub(super) fn delivery(
        &self,
        label: &str,
        target: &Target,
        revision: i64,
    ) -> Result<Option<String>, String> {
        let mut registry = self.0.lock().map_err(|_| DENIED)?;
        let slot = registry
            .slots
            .get_mut(label)
            .filter(|s| s.spec.target == *target)
            .ok_or(DENIED)?;
        if matches!(slot.stage, Stage::Active) {
            return Ok(None);
        }
        let token = ids::new_id()?;
        slot.stage = Stage::Delivered {
            token: token.clone(),
            revision,
            ready: false,
        };
        Ok(Some(token))
    }

    pub(super) fn acknowledge(
        &self,
        label: &str,
        token: &str,
        target: &Target,
        revision: i64,
    ) -> Result<(), String> {
        let mut registry = self.0.lock().map_err(|_| DENIED)?;
        let slot = registry
            .slots
            .get_mut(label)
            .filter(|s| s.spec.target == *target)
            .ok_or(DENIED)?;
        match &mut slot.stage {
            Stage::Delivered {
                token: issued,
                revision: sent,
                ready,
            } if issued == token && *sent == revision && !*ready => {
                *ready = true;
                self.1.notify_all();
                Ok(())
            }
            _ => Err(DENIED.into()),
        }
    }

    // An individual view stays read-only and cannot select a new target
    // while a sibling is still loading or the group is being rolled back.
    pub(super) fn wait_for_activation(
        &self,
        label: &str,
        token: &str,
        timeout: Duration,
    ) -> Result<(), String> {
        let start = Instant::now();
        let mut registry = self.0.lock().map_err(|_| DENIED)?;
        loop {
            match &registry.slots.get(label).ok_or(DENIED)?.stage {
                Stage::Active => return Ok(()),
                Stage::Delivered {
                    token: sent,
                    ready: true,
                    ..
                } if sent == token => (),
                _ => return Err(DENIED.into()),
            }
            let Some(remaining) = timeout.checked_sub(start.elapsed()) else {
                // Native creation of a later sibling can itself be slow.
                // A renderer that already failed its activation must not
                // subsequently be counted as ready for publication.
                registry.slots.remove(label);
                registry.order.retain(|s| s != label);
                self.1.notify_all();
                return Err(TIMEOUT.into());
            };
            registry = self
                .1
                .wait_timeout(registry, remaining)
                .map_err(|_| DENIED)?
                .0;
        }
    }

    // Called only on blocking workers. Never wait with the desktop/project
    // lock held: the newly created WebViews need that lock to load their text.
    pub(super) fn wait_for_group(
        &self,
        labels: &[String],
        timeout: Duration,
    ) -> Result<(), String> {
        let start = Instant::now();
        let mut registry = self.0.lock().map_err(|_| DENIED)?;
        loop {
            let mut pending = false;
            for label in labels {
                let slot = registry.slots.get(label).ok_or(DENIED)?;
                pending |= slot.stage.confirmed().is_none();
            }
            if !pending {
                return Ok(());
            }
            let remaining = timeout.checked_sub(start.elapsed()).ok_or(TIMEOUT)?;
            registry = self
                .1
                .wait_timeout(registry, remaining)
                .map_err(|_| DENIED)?
                .0;
        }
    }
}

impl Preparation {
    // Caller owns the trusted active project while resolving current revisions.
    // No IPC, filesystem or window operations under the slot registry lock.
    pub(super) fn publish(
        &mut self,
        previous: &[String],
        current: impl Fn(&Target) -> Result<i64, String>,
    ) -> Result<(), String> {
        let mut registry = self.state.0.lock().map_err(|_| DENIED)?;
        if self.committed || !registry.pending_open {
            return Err(DENIED.into());
        }
        for label in &self.labels {
            let slot = registry.slots.get(label).ok_or(DENIED)?;
            let revision = slot.stage.confirmed().ok_or(CHANGED)?;
            if current(&slot.spec.target)? != revision {
                return Err(CHANGED.into());
            }
        }
        for label in &self.labels {
            let slot = registry.slots.get_mut(label).ok_or(DENIED)?;
            slot.resume = None;
            slot.stage = Stage::Active;
        }
        for label in previous {
            registry.slots.remove(label);
        }
        registry.order.retain(|label| !previous.contains(label));
        self.committed = true;
        self.state.1.notify_all();
        Ok(())
    }
}
