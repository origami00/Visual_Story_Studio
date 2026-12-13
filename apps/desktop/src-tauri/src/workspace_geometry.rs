//! Physical work areas and logical client sizes for auxiliary windows.
//! Avoid persisting a monitor name, absolute coordinates or an OS display id.
//! All edges are exclusive. A taskbar can be on any edge of the monitor.
pub(crate) const PLACEMENT_SCALE: u16 = 10_000;
const MINIMUM: [u32; 2] = [420, 320];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    pub origin: [i32; 2],
    pub size: [u32; 2],
    pub scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    pub position: [i32; 2],
    pub outer: [u32; 2],
    pub client: [u32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    pub position: [i32; 2],
    pub client: [u32; 2],
}

impl Frame {
    pub fn logical(self, scale: f64) -> Option<[u32; 2]> {
        if !self.valid() || !valid_scale(scale) {
            return None;
        }
        Some(self.client.map(|px| (f64::from(px) / scale).round() as u32))
    }

    fn valid(self) -> bool {
        (0..2).all(|i| self.client[i] != 0 && self.outer[i] >= self.client[i])
    }
}

fn valid_scale(scale: f64) -> bool {
    scale.is_finite() && scale > 0.0
}

impl Area {
    fn valid(self) -> bool {
        valid_scale(self.scale)
            && (0..2).all(|i| {
                self.size[i] > 0
                    && i64::from(self.origin[i]) + i64::from(self.size[i]) - 1
                        <= i64::from(i32::MAX)
            })
    }

    pub fn contains(self, frame: Frame) -> bool {
        self.valid()
            && frame.valid()
            && (0..2).all(|i| {
                let offset = i64::from(frame.position[i]) - i64::from(self.origin[i]);
                offset >= 0 && offset + i64::from(frame.outer[i]) <= i64::from(self.size[i])
            })
    }

    pub fn relative(self, frame: Frame) -> Option<[u16; 2]> {
        if !self.valid() || !frame.valid() {
            return None;
        }
        Some(std::array::from_fn(|i| {
            let travel = i64::from(self.size[i].saturating_sub(frame.outer[i]));
            let offset =
                (i64::from(frame.position[i]) - i64::from(self.origin[i])).clamp(0, travel);
            (offset * i64::from(PLACEMENT_SCALE) / travel.max(1)) as u16
        }))
    }

    /// Use the actual frame after crossing a DPI boundary. Never shrink a
    /// window below its configured minimum just to say the move succeeded.
    pub fn fit(
        self,
        frame: Frame,
        logical: [u32; 2],
        index: usize,
        anchor: Option<[u16; 2]>,
    ) -> Option<Plan> {
        if !self.valid()
            || !frame.valid()
            || anchor.is_some_and(|a| a.iter().any(|v| *v > PLACEMENT_SCALE))
        {
            return None;
        }
        let mut plan = Plan {
            position: self.origin,
            client: [0; 2],
        };
        for i in 0..2 {
            let decoration = frame.outer[i] - frame.client[i];
            let limit = self.size[i].checked_sub(decoration)?;
            let to_physical = |dip: u32| (f64::from(dip) * self.scale).round() as u32;
            let minimum = to_physical(MINIMUM[i]).max(1);
            if limit < minimum {
                return None;
            }
            plan.client[i] = to_physical(logical[i]).clamp(minimum, limit);
            let travel = i64::from(limit - plan.client[i]);
            let delta = anchor.map_or_else(
                || (travel / 2 + index.min(3) as i64 * 38).min(travel),
                |a| travel * i64::from(a[i]) / i64::from(PLACEMENT_SCALE),
            );
            plan.position[i] = i32::try_from(i64::from(self.origin[i]) + delta).ok()?;
        }
        Some(plan)
    }
}

/// Recovery stays on the author's screen. Normal detached panels use distinct
/// secondary displays if possible. Fall back to the home monitor when a saved
/// display is missing or has insufficient usable space.
pub(crate) fn candidates(
    monitors: &[Area],
    home: Option<Area>,
    prefer_other: bool,
    index: usize,
) -> Vec<Area> {
    let mut available = Vec::new();
    for &monitor in monitors {
        if monitor.valid() && !available.contains(&monitor) {
            available.push(monitor);
        }
    }
    let Some(home_index) = available.iter().position(|a| Some(*a) == home) else {
        return available;
    };
    let first = available.remove(home_index);
    if !available.is_empty() {
        let shift = index % available.len();
        available.rotate_left(shift);
    }
    if prefer_other {
        available.push(first);
    } else {
        available.insert(0, first);
    }
    available
}

#[cfg(test)]
mod tests;
