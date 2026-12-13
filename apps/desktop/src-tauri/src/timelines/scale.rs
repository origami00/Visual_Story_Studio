//! A calendar may opt into a linear conversion to an author-defined common
//! scale. No conversion is inferred from similar names, epochs or world labels.
//! This validates one known shape only. Other JSON must remain byte-preserving.
use super::{Connection, Deserialize, INVALID, MAX_SAFE_INTEGER, ids, save};

const FORMAT: &str = "vss.calendar.scale.v1";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Scale {
    format: String,
    axis_id: String,
    axis_name: String,
    local_anchor: String,
    axis_anchor: String,
    local_ticks: String,
    axis_ticks: String,
    description: String,
}

fn integer(raw: &str, min: i64, max: i64) -> bool {
    raw.parse::<i64>()
        .is_ok_and(|v| (min..=max).contains(&v) && v.to_string() == raw)
}

impl Scale {
    fn valid(&self) -> bool {
        self.format == FORMAT
            && ids::valid_id(&self.axis_id)
            && !self.axis_name.trim().is_empty()
            && self.axis_name.chars().count() <= 100
            && !self.axis_name.chars().any(char::is_control)
            && !self.description.contains('\0')
            && integer(&self.local_anchor, -MAX_SAFE_INTEGER, MAX_SAFE_INTEGER)
            && integer(&self.axis_anchor, -MAX_SAFE_INTEGER, MAX_SAFE_INTEGER)
            && integer(&self.local_ticks, 1, 1_000_000_000)
            && integer(&self.axis_ticks, 1, 1_000_000_000)
    }
}

// Precondition: the source was checked by validate_objects. Probe all root
// keys in SQLite, including duplicates. Never round-trip unknown JSON via a
// generic Value (which can drop duplicate keys and round large integers).
pub(super) fn validate(db: &Connection, source: &str) -> Result<(), String> {
    let tagged: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM json_each(?1) WHERE key='format' AND atom=?2)",
            [source, FORMAT],
            |row| row.get(0),
        )
        .map_err(save::sql_error)?;
    if tagged && !serde_json::from_str::<Scale>(source).is_ok_and(|s| s.valid()) {
        return Err(INVALID.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_validated_explicit_exact_scales_are_recognised() {
        let db = Connection::open_in_memory().unwrap();
        let original = json!({
            "format":FORMAT,"axisId":ids::new_id().unwrap(),"axisName":"航海日",
            "localAnchor":"-9007199254740991","axisAnchor":"9007199254740991",
            "localTicks":"1000000000","axisTicks":"1","description":"海港立碑为零点"
        });
        let raw = original.to_string();
        validate(&db, &raw).unwrap();
        for (key, value) in [
            ("axisId", json!("航海日")),
            ("axisName", json!("  ")),
            ("axisName", json!("换\n行")),
            ("localAnchor", json!("9007199254740992")),
            ("axisAnchor", json!("-0")),
            ("axisAnchor", json!("1.0")),
            ("axisTicks", json!(2)),
            ("axisTicks", json!("0")),
            ("localTicks", json!("+1")),
            ("localTicks", json!("01")),
            ("localTicks", json!("1000000001")),
            ("extra", json!("new")),
        ] {
            let mut bad = original.clone();
            bad[key] = value;
            assert_eq!(validate(&db, &bad.to_string()).unwrap_err(), INVALID);
        }
        for key in ["format", "axisName", "localTicks"] {
            let ambiguous = format!(r#"{{"{key}":"other",{}"#, &raw[1..]);
            assert_eq!(validate(&db, &ambiguous).unwrap_err(), INVALID);
            let shadowed = format!(r#"{},"{key}":"other"}}"#, &raw[..raw.len() - 1]);
            assert_eq!(validate(&db, &shadowed).unwrap_err(), INVALID);
        }
        validate(
            &db,
            r#"{"format":"vss.calendar.scale.v2","ticks":900719925474099312345}"#,
        )
        .unwrap();
        validate(&db, r#"{"metadata":{"format":"vss.calendar.scale.v1"}}"#).unwrap();
    }
}
