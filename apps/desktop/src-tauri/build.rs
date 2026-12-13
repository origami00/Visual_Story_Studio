use std::env;

const SOURCE: &str = "VSS_DESKTOP_DELIVERY_SHA";
const LINEAGE: &str = "VSS_DESKTOP_DELIVERY_LINEAGE_SHA";

fn delivery_stamp() -> Option<String> {
    let source = env::var_os(SOURCE);
    let lineage = env::var_os(LINEAGE);
    match (source, lineage) {
        (None, None) => None,
        (Some(source), Some(lineage)) => {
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
            let mut bytes = format!("VSS-PORTABLE-DEV:{source}:{lineage}\0").into_bytes();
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
            Some(format!("9001 RCDATA\nBEGIN\n    {}\nEND", words.join(", ")))
        }
        _ => panic!("Both Development delivery hashes are required."),
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed={SOURCE}");
    println!("cargo:rerun-if-env-changed={LINEAGE}");
    // Build scripts run on the host even when the target is Windows.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if let Some(stamp) = delivery_stamp() {
        assert_eq!(
            env::var("TARGET").as_deref(),
            Ok("x86_64-pc-windows-msvc"),
            "Portable delivery uses the audited Windows x64 MSVC target"
        );
        let windows = tauri_build::WindowsAttributes::new().append_rc_content(stamp);
        tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
            .expect("Build verified Development Windows resources");
    } else {
        tauri_build::build();
    }
}
