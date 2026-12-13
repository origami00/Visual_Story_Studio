//! Reject duplicate/unknown fields and oversized trees before untagged decoding.
use super::{BUDGET, INVALID};
use serde::de::{DeserializeSeed, Error, MapAccess, Visitor};
use std::{collections::HashSet, fmt};
struct Scan<'a> {
    objects: &'a mut usize,
}
impl<'de> DeserializeSeed<'de> for Scan<'_> {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Scan<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a bounded layout field")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        *self.objects += 1;
        if *self.objects > 48 {
            return Err(A::Error::custom(BUDGET));
        }
        let mut keys = HashSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if ![
                "schema", "name", "layout", "id", "kind", "axis", "ratio", "first", "second",
            ]
            .contains(&key.as_str())
                || !keys.insert(key)
            {
                return Err(A::Error::custom(INVALID));
            }
            map.next_value_seed(Scan {
                objects: self.objects,
            })?;
        }
        Ok(())
    }
    fn visit_str<E: Error>(self, _: &str) -> Result<(), E> {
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
}
pub(super) fn check(bytes: &[u8]) -> Result<(), String> {
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    Scan { objects: &mut 0 }
        .deserialize(&mut deserializer)
        .map_err(|e| {
            if e.to_string().contains(BUDGET) {
                BUDGET
            } else {
                INVALID
            }
        })?;
    deserializer.end().map_err(|_| INVALID.into())
}
