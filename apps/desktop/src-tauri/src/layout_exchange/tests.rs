use super::*;
use serde_json::json;
fn fixture() -> Template {
    serde_json::from_value(json!({"name":"公开写作布局","layout":{"id":"private-project-00000001","axis":"x","ratio":0.41,"first":{"id":"script","kind":"script"},"second":{"id":"private-device-00000002","axis":"y","ratio":0.6,"first":{"id":"private-chapter-00000003","kind":"preview"},"second":{"id":"private-task-00000004","kind":"history"}}}})).unwrap()
}
#[test]
fn export_has_only_public_name_geometry_roles_and_neutral_preorder_ids() {
    let checked = export(fixture()).unwrap();
    let text = std::str::from_utf8(&checked.bytes).unwrap();
    assert!(!text.contains("private"));
    assert!(!text.contains("000000"));
    assert!(text.contains("pane-4"));
    assert!(text.contains("split-3"));
    let imported = inspect(&checked.bytes).unwrap();
    assert_eq!(imported.template, checked.template);
    assert_eq!(imported.bytes, checked.bytes);
    let mut changed = fixture();
    if let Node::Split(root) = &mut changed.layout {
        root.id = "another-identity".into();
    }
    assert_eq!(export(changed).unwrap().bytes, checked.bytes);
}
#[test]
fn duplicated_escaped_and_unknown_fields_never_turn_into_a_template() {
    let data = String::from_utf8(export(fixture()).unwrap().bytes).unwrap();
    for body in [
        data.replacen("\"name\":", "\"name\":\"older\",\"name\":", 1),
        data.replacen(
            "\"id\":\"script\"",
            "\"id\":\"script\",\"id\":\"script\"",
            1,
        ),
        data.replacen(
            "\"id\":\"script\"",
            "\"i\\u0064\":\"script\",\"id\":\"script\"",
            1,
        ),
        data.replacen(
            "\"kind\":\"script\"",
            "\"kind\":\"script\",\"kind\":\"script\"",
            1,
        ),
        data.replacen("\"ratio\":0.41", "\"ratio\":0.2,\"ratio\":0.41", 1),
        data.replacen("\"name\":", "\"projectId\":\"secret\",\"name\":", 1),
        data.replacen(
            "\"kind\":\"script\"",
            "\"kind\":\"script\",\"text\":\"unsubmitted prose\"",
            1,
        ),
        data.replacen(
            "\"kind\":\"script\"",
            "\"kind\":\"script\",\"__proto__\":{}",
            1,
        ),
        data.replacen(
            "\"name\":",
            "\"task\":{\"path\":\"C:\\\\private\"},\"name\":",
            1,
        ),
        data.replace("workspace-layout.v1", "workspace-layout.v99"),
        data.replace("\"kind\":\"history\"", "\"kind\":\"plugin-code\""),
        data.replace("\"id\":\"pane-4\"", "\"id\":\"project-sensitive-id\""),
        data.replace("\"ratio\":0.41", "\"ratio\":1e999"),
    ] {
        assert!(inspect(body.as_bytes()).is_err(), "accepted {body}");
    }
}
#[test]
fn exact_shared_layout_limits_and_single_primary_editor_are_enforced() {
    let mut layout = Node::View(View {
        id: "script".into(),
        kind: Kind::Script,
    });
    for i in 0..23 {
        layout = Node::Split(Split {
            id: format!("split-{i}"),
            axis: Axis::Y,
            ratio: 0.5,
            first: Box::new(layout),
            second: Box::new(Node::View(View {
                id: format!("ref-{i}"),
                kind: Kind::Preview,
            })),
        });
    }
    let legal = export(Template {
        name: "边界布局".into(),
        layout: layout.clone(),
    })
    .unwrap();
    assert!(inspect(&legal.bytes).is_ok());
    let oversized = Node::Split(Split {
        id: "overflow".into(),
        axis: Axis::X,
        ratio: 0.5,
        first: Box::new(layout),
        second: Box::new(Node::View(View {
            id: "extra".into(),
            kind: Kind::Tree,
        })),
    });
    assert_eq!(
        export(Template {
            name: "越界布局".into(),
            layout: oversized
        })
        .err()
        .unwrap(),
        BUDGET
    );
    for ratio in [0.0, -0.0, -0.1, 1.0, f64::INFINITY, f64::NAN] {
        let mut template = fixture();
        if let Node::Split(root) = &mut template.layout {
            root.ratio = ratio;
        }
        assert!(export(template).is_err());
    }
    assert!(
        export(Template {
            name: "没有正文区域".into(),
            layout: Node::View(View {
                id: "ref".into(),
                kind: Kind::Tree
            })
        })
        .is_err()
    );
    assert!(inspect(&vec![b' '; LIMIT + 1]).is_err());
    let deep = format!("{}null{}", "[".repeat(150), "]".repeat(150));
    assert!(inspect(deep.as_bytes()).is_err());
}
#[test]
fn display_names_cannot_carry_paths_control_or_markup_and_never_become_filenames() {
    for bad in [
        "",
        "  ",
        " 隐藏",
        "C:\\Users\\Private",
        "/home/private",
        "<script>run()</script>",
        "a\nsecret",
        "x\u{202e}exe",
        "x\u{2066}x",
    ] {
        assert!(name(bad).is_err(), "{bad}");
    }
    assert!(name(&"🎬".repeat(21)).is_err());
    assert!(name(&"🎬".repeat(20)).is_ok());
    assert!(name("公开分享 · 写作 01").is_ok());
}
