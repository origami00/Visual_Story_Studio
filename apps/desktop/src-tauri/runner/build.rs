//! The Runner deliberately compiles shared source outside this package root.
//! Track it explicitly so branch changes cannot silently reuse an older schema.
fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../crates/migration-runner");
    println!("cargo:rerun-if-changed={}", root.join("src").display());
    println!("cargo:rerun-if-changed={}", root.join("database").display());
}
