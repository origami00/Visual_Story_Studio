use super::*;
use sha2::Digest;
const SAMPLE: &[u8] =
    include_bytes!("../../../../tests/extensions-author-review.vss-extension.json");
pub(super) fn author_manifest() -> Manifest {
    Manifest::parse(SAMPLE).unwrap()
}
fn output(manifest: &Manifest, text: &str) -> Value {
    serde_json::to_value(
        calculate(
            manifest,
            &request(0, &manifest.digest().unwrap()),
            "合成章节",
            text,
        )
        .unwrap(),
    )
    .unwrap()
}
fn selected(normalized: &str, finding: &Value) -> String {
    let units: Vec<_> = normalized.encode_utf16().collect();
    String::from_utf16(
        &units[finding["start"].as_u64().unwrap() as usize
            ..finding["end"].as_u64().unwrap() as usize],
    )
    .unwrap()
}
#[test]
fn v1_digest_and_old_rule_execution_remain_compatible_while_v2_is_explicit() {
    let old = parsed(&rule_manifest());
    assert_eq!(
        old.digest().unwrap(),
        "2e4344b6f3222e1ce0222dfe18c2cc7349c5dccf27099e55e033327e1c05c1b4"
    );
    let r = output(&old, "🪶灯灯\r\n便笺");
    let f = r["output"]["findings"].as_array().unwrap();
    assert_eq!(f[0]["column"], 2);
    assert_eq!(f[1]["column"], 3);
    assert_eq!(selected("🪶灯灯\n便笺", &f[0]), "灯");
    let mut newer: Value = serde_json::from_slice(SAMPLE).unwrap();
    newer["contractVersion"] = json!(1);
    assert!(Manifest::parse(&serde_json::to_vec(&newer).unwrap()).is_err());
    assert_eq!(author_manifest().contract_version, 2);
}
#[test]
fn terminology_prefers_longest_forms_and_returns_exact_unicode_lf_utf16_ranges() {
    let text = "𠮷\r\ne\u{301} 星际渡轮与渡船。（跨行\n配对）\r末尾【错）";
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let r = output(&author_manifest(), text);
    let f = r["output"]["findings"].as_array().unwrap();
    let terms: Vec<_> = f.iter().filter(|f| f["ruleId"] == "ferry-term").collect();
    assert_eq!(terms.len(), 1);
    assert_eq!(terms[0]["text"], "渡船");
    assert_eq!(terms[0]["suggestion"], "星际渡轮");
    assert_eq!(selected(&normalized, terms[0]), "渡船");
    let before = normalized.find("渡船").unwrap();
    assert_eq!(
        terms[0]["start"],
        normalized[..before].encode_utf16().count()
    );
    assert_eq!(
        r["textSha256"],
        format!("{:x}", sha2::Sha256::digest(normalized.as_bytes()))
    );
    let marks: Vec<_> = f.iter().filter(|f| f["ruleId"] == "paired-marks").collect();
    assert_eq!(marks.len(), 2);
    for f in marks {
        assert_eq!(selected(&normalized, f), f["text"].as_str().unwrap());
        assert_eq!(f["line"], 4);
    }
    assert_eq!(output(&author_manifest(), text), r);
}
#[test]
fn word_mode_is_case_sensitive_and_does_not_match_inside_larger_words() {
    let mut v: Value = serde_json::from_slice(SAMPLE).unwrap();
    v["action"]["rules"] = json!([{"kind":"terminology","id":"english","label":"作者用词","preferred":"colour","variants":["color"],"matchMode":"word","severity":"advice"}]);
    let m = parsed(&v);
    let r = output(
        &m,
        "discoloration COLOR color_code color. 𠮷color e\u{301}color colour",
    );
    let f = r["output"]["findings"].as_array().unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(f[0]["text"], "color");
}
#[test]
fn punctuation_scope_is_explicit_balanced_nested_marks_and_apostrophes_are_not_guessed() {
    let m = author_manifest();
    assert!(
        output(&m, "“她说（【你好】）\n继续。” don’t 'literal'")["output"]["findings"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let mut v: Value = serde_json::from_slice(SAMPLE).unwrap();
    v["action"]["rules"] = json!([{"kind":"pairedPunctuation","id":"pair","label":"逐行","pairs":[{"open":"“","close":"”"}],"acrossLines":false,"severity":"advice"}]);
    let r = output(&parsed(&v), "“上行\n下行”");
    assert_eq!(r["output"]["findings"].as_array().unwrap().len(), 2);
}
#[test]
fn limits_are_predictable_and_never_claim_unread_suffixes_are_unclosed() {
    let r = output(
        &author_manifest(),
        &format!("{}{}", "（".repeat(257), "）".repeat(257)),
    );
    assert_eq!(r["output"]["truncated"], true);
    let f = r["output"]["findings"].as_array().unwrap();
    assert_eq!(f.len(), 2);
    assert!(f.iter().any(|f| {
        f["message"]
            .as_str()
            .is_some_and(|m| m.contains("后续未继续检查"))
    }));
    assert!(!f.iter().any(|f| {
        f["message"]
            .as_str()
            .is_some_and(|m| m.contains("尚未找到"))
    }));
    let r = output(&author_manifest(), &"渡船 ".repeat(2000));
    assert_eq!(r["output"]["findings"].as_array().unwrap().len(), 500);
    assert_eq!(r["output"]["truncated"], true);
    let long = output(
        &parsed(&rule_manifest()),
        &format!("{}灯", "𠮷".repeat(2000)),
    );
    let f = &long["output"]["findings"][0];
    assert!(f["text"].as_str().unwrap().encode_utf16().count() <= 320);
}
#[test]
fn v2_rejects_unbounded_rules_scripts_unknown_pairs_and_duplicate_forms() {
    let valid: Value = serde_json::from_slice(SAMPLE).unwrap();
    for fault in [
        "script",
        "duplicate",
        "same",
        "pair",
        "depth-field",
        "long",
        "many",
    ] {
        let mut v = valid.clone();
        match fault {
            "script" => v["action"]["rules"][0]["script"] = json!("fetch('ignored')"),
            "duplicate" => v["action"]["rules"][0]["variants"] = json!(["渡船", "渡船"]),
            "same" => v["action"]["rules"][0]["variants"] = json!(["星际渡轮"]),
            "pair" => v["action"]["rules"][1]["pairs"] = json!([{"open":"\"","close":"\""}]),
            "depth-field" => v["action"]["rules"][1]["maxDepth"] = json!(1000000),
            "long" => v["action"]["rules"][0]["preferred"] = json!("𠮷".repeat(81)),
            "many" => {
                let mut r = v["action"]["rules"][0].clone();
                r["variants"] = json!(["a", "b", "c", "d", "e", "f", "g", "h"]);
                v["action"]["rules"] = json!(
                    (0..8)
                        .map(|i| {
                            let mut r = r.clone();
                            r["id"] = json!(format!("rule-{i}"));
                            r
                        })
                        .collect::<Vec<_>>()
                );
            }
            _ => unreachable!(),
        }
        assert!(
            Manifest::parse(&serde_json::to_vec(&v).unwrap()).is_err(),
            "{fault}"
        );
    }
}
#[test]
fn actual_sqlite_preview_is_single_chapter_readonly_stale_safe_and_exact_version_authorized() {
    let (mut db, project) = studio_tests::migrated_memory();
    let actor = ids::new_id().unwrap();
    let work = save::create_work(
        &mut db,
        &project,
        &actor,
        "只读审阅",
        &ids::new_id().unwrap(),
    )
    .unwrap();
    save::save(
        &mut db,
        &project,
        &actor,
        save::Edit {
            document: &work.document_id,
            chapter: Some(&work.chapters[0].id),
            expected: work.revision,
            text: "𠮷\r\n渡船（",
            command: &ids::new_id().unwrap(),
        },
    )
    .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let settings = Settings::fixture(temp.path()).unwrap();
    let m = author_manifest();
    let digest = m.digest().unwrap();
    settings.install(0, &ids::new_id().unwrap(), m).unwrap();
    let req:RunRequest=serde_json::from_value(json!({"projectId":project,"documentId":work.document_id,"chapterId":work.chapters[0].id,"documentRevision":2,"registryRevision":1,"extensionId":"org.example.vss-author-review","manifestSha256":digest})).unwrap();
    assert_eq!(
        settings
            .run(&req, |m| preview_saved(&db, &project, m, &req))
            .unwrap_err(),
        "EXTENSION_PERMISSION_DENIED"
    );
    let approve:ChangeRequest=serde_json::from_value(json!({"expectedRevision":1,"commandId":ids::new_id().unwrap(),"edit":{"kind":"setEnabled","extensionId":req.extension_id,"manifestSha256":digest,"enabled":true,"approvedCapabilities":["readSavedChapter"]}})).unwrap();
    settings.change(approve).unwrap();
    let mut req = req;
    req.registry_revision = 2;
    let before = crate::manuscripts::get(&db, &project, &work.document_id).unwrap();
    let changes = db.total_changes();
    let result = settings
        .run(&req, |m| preview_saved(&db, &project, m, &req))
        .unwrap();
    assert_eq!(db.total_changes(), changes);
    assert_eq!(
        serde_json::to_value(result).unwrap()["output"]["findings"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        crate::manuscripts::get(&db, &project, &work.document_id)
            .unwrap()
            .chapters,
        before.chapters
    );
    let other = save::create_work(
        &mut db,
        &project,
        &actor,
        "其他章节不能借标识读取",
        &ids::new_id().unwrap(),
    )
    .unwrap();
    let mut foreign: Value = serde_json::to_value(&req).unwrap();
    foreign["chapterId"] = json!(other.chapters[0].id);
    let foreign = serde_json::from_value(foreign).unwrap();
    assert_eq!(
        settings
            .run(&foreign, |m| preview_saved(&db, &project, m, &foreign))
            .unwrap_err(),
        "EXTENSION_DOCUMENT_CHANGED"
    );
    let mut upgrade: Value = serde_json::from_slice(SAMPLE).unwrap();
    upgrade["version"] = json!("1.1.0");
    let newer = parsed(&upgrade);
    let new_hash = newer.digest().unwrap();
    settings.install(2, &ids::new_id().unwrap(), newer).unwrap();
    req.registry_revision = 3;
    req.manifest_sha256 = new_hash;
    assert_eq!(
        settings
            .run(&req, |m| preview_saved(&db, &project, m, &req))
            .unwrap_err(),
        "EXTENSION_PERMISSION_DENIED"
    );
}
