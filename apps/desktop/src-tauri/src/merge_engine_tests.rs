use super::*;
fn picks(plan: &Merge, pick: Pick) -> Vec<Choice> {
    plan.segments
        .iter()
        .filter_map(|s| {
            if let Segment::Conflict { id, .. } = s {
                Some(Choice {
                    id: id.clone(),
                    pick: pick.clone(),
                    text: None,
                })
            } else {
                None
            }
        })
        .collect()
}
#[test]
fn combines_non_overlapping_changes_within_a_paragraph_and_across_lines() {
    for (base, left, right, expected) in [
        ("甲乙丙丁", "A乙丙丁", "甲乙丙B", "A乙丙B"),
        (
            "one\ntwo\nthree\n",
            "ONE\ntwo\nthree\n",
            "one\ntwo\nTHREE\n",
            "ONE\ntwo\nTHREE\n",
        ),
        ("abc", "Xabc", "abcY", "XabcY"),
    ] {
        let plan = merge(base, left, right).unwrap();
        assert_eq!(plan.conflicts, 0);
        assert_eq!(resolve(&plan, &[]).unwrap(), expected);
    }
}
#[test]
fn overlapping_edits_require_each_conflict_and_accept_exact_custom_text() {
    let plan = merge("abc", "aLEFTc", "aRIGHTc").unwrap();
    assert_eq!(plan.conflicts, 1);
    assert_eq!(resolve(&plan, &[]).unwrap_err(), "MERGE_UNRESOLVED");
    assert_eq!(resolve(&plan, &picks(&plan, Pick::Left)).unwrap(), "aLEFTc");
    assert_eq!(
        resolve(&plan, &picks(&plan, Pick::Right)).unwrap(),
        "aRIGHTc"
    );
    let mut choices = picks(&plan, Pick::Custom);
    choices[0].text = Some("　自定\r\n🎬　".into());
    assert_eq!(resolve(&plan, &choices).unwrap(), "a　自定\r\n🎬　c");
    let duplicate = vec![choices[0].clone(), choices[0].clone()];
    assert!(resolve(&plan, &duplicate).is_err());
    choices[0].id = "wrong-preview".into();
    assert!(resolve(&plan, &choices).is_err());
}
#[test]
fn identical_edits_are_not_duplicated_and_insertion_order_is_never_guessed() {
    let plan = merge("abc", "abXc", "abXc").unwrap();
    assert_eq!(resolve(&plan, &[]).unwrap(), "abXc");
    let plan = merge("abc", "abLEFTc", "abRIGHTc").unwrap();
    assert_eq!(plan.conflicts, 1);
    assert_eq!(resolve(&plan, &picks(&plan, Pick::Base)).unwrap(), "abc");
    let plan = merge("abc", "ac", "aXbc").unwrap();
    assert_eq!(plan.conflicts, 0);
    assert_eq!(resolve(&plan, &[]).unwrap(), "aXc");
}
#[test]
fn scalar_boundaries_and_mixed_line_endings_are_preserved_exactly() {
    let base = "🎬甲\r\n乙\r丙\n尾";
    let left = "🎥甲\r\n乙\r丙\n尾";
    let right = "🎬甲\r\n乙\r丙\n新尾";
    let plan = merge(base, left, right).unwrap();
    assert_eq!(resolve(&plan, &[]).unwrap(), "🎥甲\r\n乙\r丙\n新尾");
    let plan = merge("🎬甲\r\n", "🎬左\r\n", "🎬右\r\n").unwrap();
    let conflict = plan
        .segments
        .iter()
        .find(|s| matches!(s, Segment::Conflict { .. }))
        .unwrap();
    if let Segment::Conflict {
        start_utf16,
        end_utf16,
        ..
    } = conflict
    {
        assert_eq!((*start_utf16, *end_utf16), (2, 3))
    }
    let plan = merge("A\r\nB", "A\rXB", "A\r\nBC").unwrap();
    let text = resolve(&plan, &picks(&plan, Pick::Left)).unwrap();
    assert!(text.contains("\rX"));
    assert!(text.ends_with('C'));
}
#[test]
fn repeated_paragraphs_and_complex_clusters_are_not_aligned_arbitrarily() {
    let repeated = merge("重复\n重复\n尾\n", "重复\n尾\n", "改写\n重复\n尾\n").unwrap();
    assert!(repeated.coarse && repeated.conflicts > 0);
    assert_eq!(
        resolve(&repeated, &picks(&repeated, Pick::Left)).unwrap(),
        "重复\n尾\n"
    );
    assert_eq!(
        resolve(&repeated, &picks(&repeated, Pick::Right)).unwrap(),
        "改写\n重复\n尾\n"
    );
    let plan = merge("重复\n重复\n尾\n", "重复\n尾\n", "重复\n改写\n尾\n").unwrap();
    assert!(plan.conflicts > 0);
    assert_eq!(
        resolve(&plan, &picks(&plan, Pick::Right)).unwrap(),
        "重复\n改写\n尾\n"
    );
    let plan = merge("家👨‍👩‍👧‍👦e\u{301}尾", "新家👨‍👩‍👧‍👦e\u{301}尾", "家👨‍👩‍👧‍👦e\u{301}终").unwrap();
    assert!(plan.coarse);
    assert!(plan.conflicts > 0);
    assert_eq!(
        resolve(&plan, &picks(&plan, Pick::Left)).unwrap(),
        "新家👨‍👩‍👧‍👦e\u{301}尾"
    );
}
#[test]
fn large_sparse_changes_merge_without_quadratic_tables_and_budget_fallback_is_lossless() {
    let base = "甲".repeat(200_000);
    let left = format!("左{}", &base[3..]);
    let right = format!("{}右", &base[..base.len() - 3]);
    let plan = merge(&base, &left, &right).unwrap();
    assert_eq!(plan.conflicts, 0);
    assert_eq!(
        resolve(&plan, &[]).unwrap(),
        format!("左{}右", &base[3..base.len() - 3])
    );
    let base = "ab".repeat(30_000);
    let left = "cd".repeat(30_000);
    let right = "ef".repeat(30_000);
    let plan = merge(&base, &left, &right).unwrap();
    assert!(plan.coarse);
    assert_eq!(resolve(&plan, &picks(&plan, Pick::Right)).unwrap(), right);
    let huge = "x".repeat(MAX_BYTES / 2);
    assert_eq!(merge(&huge, &huge, &huge).unwrap_err(), TOO_LARGE);
}
#[test]
fn every_bounded_edit_map_reconstructs_the_complete_input() {
    let words = [
        "",
        "a",
        "b",
        "🙂",
        "\r\n",
        "a\na\n",
        "a🙂b",
        "\rX",
        "同\r\n同\n尾",
        "同\n尾",
        "e\u{301}",
        "a\rb\n",
    ];
    for base in words {
        for other in words {
            let mut budget = Budget {
                cells: CELLS,
                coarse: false,
            };
            let edits = diff(base, other, &mut budget);
            let output = region(base, 0, base.len(), &edits.iter().collect::<Vec<_>>()).unwrap();
            assert_eq!(output, other, "base={base:?} other={other:?}");
        }
    }
}
