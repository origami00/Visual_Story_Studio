mod review_tests;
mod review_ui;
use super::*;
use crate::{ids, save, studio_tests};
use serde_json::{Value, json};

const ID: &str = "org.synthetic.prose";

fn declaration(version: &str, action: Value) -> Value {
    json!({
        "contractVersion":1,"extensionId":ID,"version":version,"hostRequirement":"^0.1",
        "name":"合成格式检查","publisher":"合成出版者","description":"只用于扩展协议测试。",
        "capabilities":["readSavedChapter"],"action":action
    })
}

fn rule_manifest() -> Value {
    declaration(
        "1.0.0",
        json!({"kind":"review","rules":[
            {"kind":"literal","id":"token","label":"修订提示","needle":"灯","severity":"warning"},
            {"kind":"maxLineLength","id":"line","label":"较长的行","characters":5,"severity":"advice"}
        ]}),
    )
}

fn parsed(value: &Value) -> Manifest {
    Manifest::parse(&serde_json::to_vec(value).unwrap()).unwrap()
}

fn change(revision: i64, command: &str, digest: &str, enabled: bool, grant: bool) -> ChangeRequest {
    serde_json::from_value(json!({
        "expectedRevision":revision,"commandId":command,
        "edit":{"kind":"setEnabled","extensionId":ID,"manifestSha256":digest,"enabled":enabled,
                "approvedCapabilities":if grant {vec!["readSavedChapter"]} else {vec![]}}
    }))
    .unwrap()
}

fn request(revision: i64, digest: &str) -> RunRequest {
    serde_json::from_value(json!({
        "projectId":"project","documentId":"document","chapterId":"chapter","documentRevision":1,
        "registryRevision":revision,"extensionId":ID,"manifestSha256":digest
    }))
    .unwrap()
}

#[test]
fn rejects_unapproved_fields_capabilities_and_incompatible_contract() {
    let valid = rule_manifest();
    let manifest = parsed(&valid);
    assert_eq!(manifest.digest().unwrap().len(), 64);
    for key in ["script", "url", "path", "writeDocument"] {
        let mut extra = valid.clone();
        extra[key] = json!("unrecognized declaration");
        assert!(Manifest::parse(&serde_json::to_vec(&extra).unwrap()).is_err());
    }
    let mut incompatible = valid.clone();
    incompatible["hostRequirement"] = json!(">=3.0.0");
    assert_eq!(
        Manifest::parse(&serde_json::to_vec(&incompatible).unwrap()).unwrap_err(),
        "EXTENSION_INCOMPATIBLE"
    );
    incompatible["hostRequirement"] = json!("^0.1");
    incompatible["contractVersion"] = json!(3);
    assert!(Manifest::parse(&serde_json::to_vec(&incompatible).unwrap()).is_err());
    let mut broad = valid;
    broad["capabilities"] = json!(["readSavedChapter", "writeChapter"]);
    assert!(Manifest::parse(&serde_json::to_vec(&broad).unwrap()).is_err());
    assert!(Manifest::parse(b"  [1,2,3]").is_err());
}

#[test]
fn installation_defaults_to_disabled_and_exact_grants_survive_only_until_revocation() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("extension settings");
    let profile = Settings::fixture(&path).unwrap();
    let manifest = parsed(&rule_manifest());
    let digest = manifest.digest().unwrap();
    let key = ids::new_id().unwrap();
    let installed =
        serde_json::to_value(profile.install(0, &key, manifest.clone()).unwrap()).unwrap();
    assert_eq!(installed["entries"][0]["enabled"], false);
    assert_eq!(
        profile.run(&request(1, &digest), |_| Ok(())).unwrap_err(),
        "EXTENSION_PERMISSION_DENIED"
    );
    assert_eq!(
        serde_json::to_value(profile.install(0, &key, manifest).unwrap()).unwrap(),
        installed
    );
    assert_eq!(
        profile
            .change(change(1, &ids::new_id().unwrap(), &digest, true, false))
            .unwrap_err(),
        "EXTENSION_PERMISSION_DENIED"
    );
    let enable = ids::new_id().unwrap();
    profile
        .change(change(1, &enable, &digest, true, true))
        .unwrap();
    drop(profile);

    let reopened = Settings::fixture(&path).unwrap();
    let accepted = reopened
        .run(&request(2, &digest), |definition| {
            calculate(definition, &request(2, &digest), "合成章", "🪶灯灯\r\n便笺")
        })
        .unwrap();
    let data = serde_json::to_value(accepted).unwrap();
    assert_eq!(data["output"]["findings"][0]["line"], 1);
    assert_eq!(data["output"]["findings"][0]["column"], 2);
    assert_eq!(data["output"]["findings"][1]["column"], 3);
    assert_eq!(
        reopened
            .change(change(2, &enable, &digest, false, false))
            .unwrap_err(),
        "EXTENSION_COMMAND_REUSED"
    );
    reopened
        .change(change(2, &ids::new_id().unwrap(), &digest, false, false))
        .unwrap();
    assert_eq!(
        reopened.run(&request(3, &digest), |_| Ok(())).unwrap_err(),
        "EXTENSION_PERMISSION_DENIED"
    );
    let removal: ChangeRequest = serde_json::from_value(json!({
        "expectedRevision":3,"commandId":ids::new_id().unwrap(),
        "edit":{"kind":"remove","extensionId":ID,"manifestSha256":digest}
    }))
    .unwrap();
    reopened.change(removal).unwrap();
    let current = serde_json::to_value(Settings::fixture(&path).unwrap().list().unwrap()).unwrap();
    assert_eq!(current["entries"], json!([]));
    assert_eq!(current["revision"], 4);
}

#[test]
fn granting_one_exact_version_does_not_enable_an_update() {
    let temp = tempfile::tempdir().unwrap();
    let settings = Settings::fixture(&temp.path().join("extension")).unwrap();
    let installed = parsed(&rule_manifest());
    let digest = installed.digest().unwrap();
    settings
        .install(0, &ids::new_id().unwrap(), installed.clone())
        .unwrap();
    settings
        .change(change(1, &ids::new_id().unwrap(), &digest, true, true))
        .unwrap();
    let mut update = rule_manifest();
    update["version"] = json!("1.1.0");
    let update = parsed(&update);
    let new_digest = update.digest().unwrap();
    settings
        .install(2, &ids::new_id().unwrap(), update)
        .unwrap();
    assert_eq!(
        settings
            .run(&request(3, &new_digest), |_| Ok(()))
            .unwrap_err(),
        "EXTENSION_PERMISSION_DENIED"
    );
    assert_eq!(
        settings
            .install(3, &ids::new_id().unwrap(), installed)
            .unwrap_err(),
        "EXTENSION_VERSION_EXISTS"
    );
    assert_eq!(
        settings.run(&request(2, &digest), |_| Ok(())).unwrap_err(),
        "EXTENSION_CONFLICT"
    );
}

#[test]
fn previews_use_a_saved_document_revision_and_leave_its_data_unchanged() {
    let (mut db, project) = studio_tests::migrated_memory();
    let actor = ids::new_id().unwrap();
    let work = save::create_work(
        &mut db,
        &project,
        &actor,
        "合成原稿",
        &ids::new_id().unwrap(),
    )
    .unwrap();
    let chapter = &work.chapters[0];
    let raw = "甲🪶灯\r\n乙";
    let revision = save::save(
        &mut db,
        &project,
        &actor,
        save::Edit {
            document: &work.document_id,
            chapter: Some(&chapter.id),
            expected: work.revision,
            text: raw,
            command: &ids::new_id().unwrap(),
        },
    )
    .unwrap();
    let manifest = parsed(&declaration(
        "1.0.0",
        json!({"kind":"formatPreview","heading":"markdown","normalizeLineEndings":true}),
    ));
    let mut request:RunRequest=serde_json::from_value(json!({
        "projectId":project,"documentId":work.document_id,"chapterId":chapter.id,"documentRevision":revision,
        "registryRevision":1,"extensionId":ID,"manifestSha256":manifest.digest().unwrap()
    })).unwrap();
    let prior_changes = db.total_changes();
    let result =
        serde_json::to_value(preview_saved(&db, &project, &manifest, &request).unwrap()).unwrap();
    assert_eq!(db.total_changes(), prior_changes);
    assert_eq!(
        result["output"]["text"],
        format!("# {}\n\n甲🪶灯\n乙", chapter.title)
    );
    let persisted = manuscripts::get(&db, &project, &work.document_id).unwrap();
    assert_eq!(persisted.revision, revision);
    assert_eq!(persisted.chapters[0].text, raw);
    let current_chapter = std::mem::replace(&mut request.chapter_id, ids::new_id().unwrap());
    assert_eq!(
        preview_saved(&db, &project, &manifest, &request).unwrap_err(),
        "EXTENSION_DOCUMENT_CHANGED"
    );
    request.chapter_id = current_chapter;
    request.document_revision -= 1;
    assert_eq!(
        preview_saved(&db, &project, &manifest, &request).unwrap_err(),
        "EXTENSION_DOCUMENT_CHANGED"
    );
    assert_eq!(
        preview_saved(&db, "wrong-project", &manifest, &request).unwrap_err(),
        "EXTENSION_PERMISSION_DENIED"
    );
    request.document_revision = revision;
    db.execute(
        "UPDATE documents SET status='archived' WHERE id=?1",
        [&work.document_id],
    )
    .unwrap();
    assert_eq!(
        preview_saved(&db, &project, &manifest, &request).unwrap_err(),
        "EXTENSION_DOCUMENT_CHANGED"
    );
}

#[test]
fn a_locked_profile_cannot_revoke_or_run_until_the_other_operation_finishes() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("shared extensions");
    let settings = Settings::fixture(&path).unwrap();
    let manifest = parsed(&rule_manifest());
    let digest = manifest.digest().unwrap();
    settings
        .install(0, &ids::new_id().unwrap(), manifest)
        .unwrap();
    settings
        .change(change(1, &ids::new_id().unwrap(), &digest, true, true))
        .unwrap();
    let other = Settings::fixture(&path).unwrap();
    let revoke = ids::new_id().unwrap();
    settings
        .run(&request(2, &digest), |_| {
            assert_eq!(
                other
                    .change(change(2, &revoke, &digest, false, false))
                    .unwrap_err(),
                "EXTENSION_BUSY"
            );
            Ok(())
        })
        .unwrap();
    other
        .change(change(2, &revoke, &digest, false, false))
        .unwrap();
    assert_eq!(
        settings.run(&request(3, &digest), |_| Ok(())).unwrap_err(),
        "EXTENSION_PERMISSION_DENIED"
    );
}

#[test]
fn a_native_selection_is_bound_to_its_manifest_and_does_not_survive_release() {
    let temp = tempfile::tempdir().unwrap();
    let settings = Settings::fixture(&temp.path().join("settings")).unwrap();
    let selection = SelectionState::default();
    let manifest = parsed(&rule_manifest());
    let digest = manifest.digest().unwrap();
    let response = serde_json::to_value(
        selection
            .issue("synthetic.vss-extension.json".into(), manifest)
            .unwrap(),
    )
    .unwrap();
    let token = response["selection"].as_str().unwrap();
    let command = ids::new_id().unwrap();
    assert_eq!(
        selection
            .install(&settings, "forged", &digest, 0, &command)
            .unwrap_err(),
        "EXTENSION_SELECTION_EXPIRED"
    );
    assert_eq!(
        selection
            .install(&settings, token, &"0".repeat(64), 0, &command)
            .unwrap_err(),
        "EXTENSION_CONFLICT"
    );
    selection.release(token).unwrap();
    assert_eq!(
        selection
            .install(&settings, token, &digest, 0, &command)
            .unwrap_err(),
        "EXTENSION_SELECTION_EXPIRED"
    );
    assert_eq!(
        serde_json::to_value(settings.list().unwrap()).unwrap()["revision"],
        0
    );
}
