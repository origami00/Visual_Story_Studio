//! Bound metadata before materialising container trees, as well as text bytes.
//! Deadlines are cooperative; a single OS/SQLite operation is not preempted.
use super::{BUDGET, INVALID, check};
use serde::{
    Deserialize, Deserializer,
    de::{DeserializeSeed, Error, MapAccess, SeqAccess, Visitor},
};
use std::{
    fmt,
    marker::PhantomData,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};
const MAX_NODES: usize = 2_000_000;
pub(super) struct Budget<'a> {
    flag: Option<&'a AtomicBool>,
    started: Instant,
}
impl<'a> Budget<'a> {
    pub fn new(flag: Option<&'a AtomicBool>) -> Self {
        Self {
            flag,
            started: Instant::now(),
        }
    }
    pub fn check(&self) -> Result<(), String> {
        if let Some(flag) = self.flag {
            check(flag)?
        }
        if self.started.elapsed() > Duration::from_secs(30) {
            return Err(BUDGET.into());
        }
        Ok(())
    }
}
struct Count<'a, 'b> {
    nodes: usize,
    budget: &'a Budget<'b>,
}
struct Scan<'a, 'b, 'c>(&'a mut Count<'b, 'c>);
impl<'de> DeserializeSeed<'de> for Scan<'_, '_, '_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        self.0.nodes += 1;
        if self.0.nodes > MAX_NODES {
            return Err(D::Error::custom(BUDGET));
        }
        if self.0.nodes.is_multiple_of(1024) {
            self.0.budget.check().map_err(D::Error::custom)?
        }
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Scan<'_, '_, '_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("bounded JSON metadata")
    }
    fn visit_bool<E: Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E: Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_none<E: Error>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E: Error>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
        while a.next_element_seed(Scan(&mut *self.0))?.is_some() {}
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
        while a.next_key_seed(Scan(&mut *self.0))?.is_some() {
            a.next_value_seed(Scan(&mut *self.0))?;
        }
        Ok(())
    }
}
pub(super) fn inspect(raw: &[u8], budget: &Budget<'_>) -> Result<(), String> {
    budget.check()?;
    let mut d = serde_json::Deserializer::from_slice(raw);
    let mut count = Count { nodes: 0, budget };
    Scan(&mut count).deserialize(&mut d).map_err(|e| {
        if e.to_string().contains(BUDGET) {
            BUDGET
        } else {
            INVALID
        }
    })?;
    d.end().map_err(|_| INVALID)?;
    budget.check()
}
pub(super) fn value(raw: &str) -> Result<serde_json::Value, String> {
    let budget = Budget::new(None);
    inspect(raw.as_bytes(), &budget)?;
    serde_json::from_str(raw).map_err(|_| INVALID.into())
}
fn vec_limit<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
    limit: usize,
) -> Result<Vec<T>, D::Error> {
    struct Limited<T>(usize, PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Limited<T> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("bounded array")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Vec<T>, A::Error> {
            let mut result = Vec::new();
            while let Some(value) = a.next_element()? {
                if result.len() >= self.0 {
                    return Err(A::Error::custom(BUDGET));
                }
                result.push(value);
            }
            Ok(result)
        }
    }
    d.deserialize_seq(Limited(limit, PhantomData))
}
pub(super) fn vec64<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    vec_limit(d, 64)
}
pub(super) fn versions<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    vec_limit(d, 256)
}
pub(super) fn rows<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    vec_limit(d, 8192)
}
pub(super) fn units<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    vec_limit(d, 20_000)
}
pub(super) fn blobs<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<std::collections::BTreeMap<String, String>, D::Error> {
    struct Blobs;
    impl<'de> Visitor<'de> for Blobs {
        type Value = std::collections::BTreeMap<String, String>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("bounded content dictionary")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
            let mut result = Self::Value::new();
            let mut bytes = 0usize;
            while let Some(key) = a.next_key::<String>()? {
                if result.len() >= 8192 * 32
                    || key.len() != 64
                    || !key
                        .bytes()
                        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
                {
                    return Err(A::Error::custom(BUDGET));
                }
                let text = a.next_value::<String>()?;
                bytes = bytes
                    .checked_add(text.len())
                    .ok_or_else(|| A::Error::custom(BUDGET))?;
                if bytes > 64 * 1024 * 1024 || result.insert(key, text).is_some() {
                    return Err(A::Error::custom(BUDGET));
                }
            }
            Ok(result)
        }
    }
    d.deserialize_map(Blobs)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn elapsed_and_cancel_budgets_are_independent() {
        let past = Instant::now() - Duration::from_secs(31);
        assert_eq!(
            Budget {
                flag: None,
                started: past
            }
            .check()
            .unwrap_err(),
            BUDGET
        );
        let flag = AtomicBool::new(true);
        assert_eq!(
            Budget {
                flag: Some(&flag),
                started: Instant::now()
            }
            .check()
            .unwrap_err(),
            "HISTORY_PACK_CANCELLED"
        );
    }
}
