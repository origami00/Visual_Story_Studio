//! The Runner deliberately compiles shared source outside this package root.
//! Track it explicitly so branch changes cannot silently reuse an older schema.
fn main() {
    // The checkout may change while Cargo retains the same filesystem
    // timestamps on the shared source tree. The manifest lives in the host.
    println!("cargo:rerun-if-changed=../../tests/development-lineage.json");
    println!("cargo:rerun-if-env-changed=PWD");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../crates/migration-runner");
    println!("cargo:rerun-if-changed={}", root.join("src").display());
    println!("cargo:rerun-if-changed={}", root.join("database").display());
}
