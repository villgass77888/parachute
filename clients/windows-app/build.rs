//! Puts `parachute-app.manifest` into the program (and into its desktop tests,
//! which must run with the same display scaling) with the linker Rust already
//! uses. No resource compiler, no other tool, nothing for other systems.

use std::env;
use std::path::Path;

const MANIFEST: &str = "parachute-app.manifest";

fn main() {
    println!("cargo:rerun-if-changed={MANIFEST}");
    println!("cargo:rerun-if-changed=build.rs");
    let target = |name: &str| env::var(name).unwrap_or_default();
    // The system it is built for, not the one it is built on.
    if target("CARGO_CFG_TARGET_OS") != "windows" || target("CARGO_CFG_TARGET_ENV") != "msvc" {
        return;
    }
    let path = Path::new(&target("CARGO_MANIFEST_DIR")).join(MANIFEST);
    for kind in ["bins", "tests"] {
        println!("cargo:rustc-link-arg-{kind}=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-{kind}=/MANIFESTINPUT:{}", path.display());
    }
}
