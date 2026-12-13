use super::*;
use crate::shots::{Brief, Shot};

const PROJECT: &str = "00000000-0000-4000-8000-000000000001";
const WORK: &str = "00000000-0000-4000-8000-000000000002";

fn request(format: Format) -> Request {
    Request {
        project_id: PROJECT.into(),
        work_id: WORK.into(),
        shot_revision: 2,
        format,
    }
}

fn graph(input: &[(Option<i64>, &str)]) -> Graph {
    Graph {
        revision: 2,
        work_title: "合成作品".into(),
        shots: input
            .iter()
            .enumerate()
            .map(|(index, (duration, dialogue))| Shot {
                id: format!("00000000-0000-4000-8000-{:012}", index + 20),
                title: format!("合成镜头 {}", index + 1),
                source_type: "original".into(),
                node_id: None,
                source_board_id: None,
                source_item_id: None,
                duration_ms: *duration,
                production_status: "planned".into(),
                brief: Brief {
                    shot_size: String::new(),
                    camera_angle: String::new(),
                    movement: String::new(),
                    lens: String::new(),
                    visual: String::new(),
                    dialogue: (*dialogue).into(),
                    sound: String::new(),
                    notes: String::new(),
                },
                pins: Vec::new(),
            })
            .collect(),
        nodes: Vec::new(),
        sources: Vec::new(),
        assets: Vec::new(),
        review_evidence: Vec::new(),
    }
}

#[test]
fn subrip_preserves_silent_milliseconds_and_reports_text_changes() {
    let rendered = render(
        PROJECT,
        &request(Format::Srt),
        &graph(&[
            (Some(1250), "对白一\r\n \r\n第二句\t续行"),
            (Some(1500), ""),
            (Some(40), "最后一句"),
        ]),
    )
    .unwrap();
    assert_eq!(rendered.preview.cue_count, 2);
    assert_eq!(
        rendered.preview.total_timecode.as_deref(),
        Some("00:00:02,790")
    );
    assert!(matches!(
        rendered.preview.rows[0].changes.as_slice(),
        [
            Change::LineEndings,
            Change::TabsToSpaces,
            Change::BlankLinesRemoved
        ]
    ));
    let silent = &rendered.preview.rows[1];
    assert_eq!(silent.start.as_deref(), Some("00:00:01,250"));
    assert_eq!(silent.end.as_deref(), Some("00:00:02,750"));
    assert_eq!(silent.cue, None);
    assert_eq!(
        std::str::from_utf8(&rendered.payload).unwrap(),
        "1\n00:00:00,000 --> 00:00:01,250\n对白一\n第二句    续行\n\n2\n00:00:02,750 --> 00:00:02,790\n最后一句\n\n"
    );
}

#[test]
fn webvtt_encodes_cue_markup_and_subrip_refuses_ambiguous_rendering() {
    let input = graph(&[(Some(700), "<b>火 & 海</b> --> 下一句")]);
    let webvtt = render(PROJECT, &request(Format::Vtt), &input).unwrap();
    assert!(matches!(
        webvtt.preview.rows[0].changes.as_slice(),
        [Change::WebVttEntities]
    ));
    assert_eq!(
        std::str::from_utf8(&webvtt.payload).unwrap(),
        "WEBVTT\n\n1\n00:00:00.000 --> 00:00:00.700\n&lt;b&gt;火 &amp; 海&lt;/b&gt; --&gt; 下一句\n\n"
    );
    let subrip = render(PROJECT, &request(Format::Srt), &input).unwrap();
    assert!(matches!(
        subrip.preview.rows[0].issues.as_slice(),
        [Issue::SubRipMarkup]
    ));
    assert!(subrip.preview.seal.is_none());
    assert!(matches!(
        text_for_cue("a &#60; b", Format::Srt),
        Err(Issue::SubRipMarkup)
    ));
    assert!(matches!(
        text_for_cue("a &copy; b", Format::Srt),
        Err(Issue::SubRipMarkup)
    ));
    assert_eq!(
        text_for_cue("A & B", Format::Srt)
            .ok()
            .unwrap()
            .0
            .as_deref(),
        Some("A & B")
    );
    assert!(matches!(
        text_for_cue("a &nbsp b", Format::Srt),
        Err(Issue::SubRipMarkup)
    ));
    for format in [Format::Srt, Format::Vtt] {
        assert!(matches!(
            text_for_cue(r"台词{\an8}", format),
            Err(Issue::OverrideMarkup)
        ));
        assert!(matches!(
            text_for_cue(r"台词\N续行", format),
            Err(Issue::OverrideMarkup)
        ));
        assert!(
            matches!(text_for_cue("台词\u{202e}", format), Err(Issue::ControlCharacter{code}) if code == "U+202E")
        );
    }
}

#[test]
fn publication_requires_complete_valid_timing_and_at_least_one_cue() {
    let request = request(Format::Srt);
    let rendered = render(
        PROJECT,
        &request,
        &graph(&[(Some(40), "先说"), (None, ""), (Some(90), "后说")]),
    )
    .unwrap();
    assert_eq!(rendered.preview.blocker, Some("shotIssues"));
    assert_eq!(rendered.preview.total_timecode, None);
    assert!(matches!(
        rendered.preview.rows[1].issues.as_slice(),
        [Issue::UnknownDuration]
    ));
    assert_eq!(
        rendered.preview.rows[1].start.as_deref(),
        Some("00:00:00,040")
    );
    assert_eq!(rendered.preview.rows[2].start, None);
    assert_eq!(rendered.preview.rows[2].end, None);
    assert!(matches!(
        rendered.preview.rows[2].issues.as_slice(),
        [Issue::UnknownStart]
    ));
    assert_eq!(rendered.into_publication("unused").unwrap_err(), BLOCKED);
    assert_eq!(
        render(PROJECT, &request, &graph(&[]))
            .unwrap()
            .preview
            .blocker,
        Some("emptyTable")
    );
    assert_eq!(
        render(PROJECT, &request, &graph(&[(Some(2), " \n\t")]))
            .unwrap()
            .preview
            .blocker,
        Some("noDialogue")
    );
    assert_eq!(
        render(PROJECT, &request, &graph(&[(Some(0), "非零")]))
            .err()
            .as_deref(),
        Some(INVALID)
    );
}

#[test]
fn time_limits_are_explicit_and_seal_binds_silent_rows_and_identity() {
    let input = graph(&[(Some(1), "对白"), (Some(359_999_999), "")]);
    let srt = request(Format::Srt);
    let vtt = request(Format::Vtt);
    let rendered = render(PROJECT, &srt, &input).unwrap();
    assert!(matches!(
        rendered.preview.rows[1].issues.as_slice(),
        [Issue::FormatRange]
    ));
    let rendered = render(PROJECT, &vtt, &input).unwrap();
    assert_eq!(
        rendered.preview.total_timecode.as_deref(),
        Some("100:00:00.000")
    );
    let name = rendered.preview.file_name.as_ref().unwrap();
    assert!(name.ends_with(".vtt"));
    let seal = rendered.preview.seal.as_deref().unwrap();
    let shortened = render(
        PROJECT,
        &vtt,
        &graph(&[(Some(1), "对白"), (Some(359_999_998), "")]),
    )
    .unwrap();
    assert_eq!(shortened.payload, rendered.payload);
    assert_eq!(shortened.check_seal(seal).unwrap_err(), "REVISION_CONFLICT");
    let overflow = render(
        PROJECT,
        &vtt,
        &graph(&[(Some(MAX_WEBVTT_MS as i64), "对白"), (Some(1), "")]),
    )
    .unwrap();
    assert!(matches!(
        overflow.preview.rows[1].issues.as_slice(),
        [Issue::FormatRange]
    ));
    let mut stale = vtt;
    stale.shot_revision = 1;
    assert_eq!(
        render(PROJECT, &stale, &input).err().as_deref(),
        Some("REVISION_CONFLICT")
    );
    assert_eq!(render(WORK, &srt, &input).err().as_deref(), Some(INVALID));
}
