use std::env;

const SOURCE: &str = "VSS_DESKTOP_DELIVERY_SHA";
const LINEAGE: &str = "VSS_DESKTOP_DELIVERY_LINEAGE_SHA";
const GNU_SOURCE: &str = "VSS_WINDOWS_GNU_ZIP_SHA";
const GNU_LINEAGE: &str = "VSS_WINDOWS_GNU_ZIP_LINEAGE_SHA";

fn delivery_stamp() -> Option<String> {
    let (source, lineage, target, resource_id, prefix) = match (
        env::var_os(SOURCE),
        env::var_os(LINEAGE),
        env::var_os(GNU_SOURCE),
        env::var_os(GNU_LINEAGE),
    ) {
        (None, None, None, None) => return None,
        (Some(source), Some(lineage), None, None) => (
            source,
            lineage,
            "x86_64-pc-windows-msvc",
            9001,
            "VSS-PORTABLE-DEV",
        ),
        (None, None, Some(source), Some(lineage)) => (
            source,
            lineage,
            "x86_64-pc-windows-gnu",
            9002,
            "VSS-DOWNLOAD-GNU",
        ),
        _ => panic!("Set both release hashes for exactly one Windows delivery target."),
    };
    assert_eq!(
        env::var("TARGET").as_deref(),
        Ok(target),
        "Release stamp requires the matching Windows x64 toolchain"
    );
    let source = source.into_string().expect("ASCII source SHA");
    let lineage = lineage.into_string().expect("ASCII lineage SHA");
    let valid = |s: &str, length: usize| {
        s.len() == length
            && s.bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    };
    assert!(
        valid(&source, 40) && valid(&lineage, 64),
        "Invalid Development delivery stamp"
    );
    let mut bytes = format!("{prefix}:{source}:{lineage}\0").into_bytes();
    if !bytes.len().is_multiple_of(2) {
        bytes.push(0);
    }
    // Numeric RC constants have a fixed little-endian byte representation.
    let words: Vec<_> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| format!("0x{:04x}", u16::from_le_bytes(*pair)))
        .collect();
    Some(format!(
        "{resource_id} RCDATA\nBEGIN\n    {}\nEND",
        words.join(", ")
    ))
}

fn main() {
    for key in [SOURCE, LINEAGE, GNU_SOURCE, GNU_LINEAGE] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    let stamp = delivery_stamp();
    // Build scripts run on the host even when the target is Windows.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if let Some(stamp) = stamp {
        let windows = tauri_build::WindowsAttributes::new().append_rc_content(stamp);
        tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
            .expect("Build verified Development Windows resources");
    } else {
        tauri_build::build();
    }
}
