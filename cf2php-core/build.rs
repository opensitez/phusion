fn main() {
    // Tell Cargo to re-run this script if the grammar or embedded Cf runtime changes.
    // The actual parser derivation is handled by pest_derive via #[derive(Parser)]
    // in src/parser/mod.rs — no separate codegen step needed.
    println!("cargo:rerun-if-changed=cfml.pest");
    println!("cargo:rerun-if-changed=runtime/Cf");
}
