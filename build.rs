//! Build script for Guardian Agent

fn main() {
    // Tell Cargo to rerun this build script if these files change
    println!("cargo:rerun-if-changed=src/");

    // The library builds a cdylib (the Python extension module) alongside
    // the rlib. pyo3's extension-module feature skips linking libpython -
    // correct for a Python extension, whose symbols are provided by the
    // interpreter at load time - but the macOS linker refuses cdylibs with
    // undefined symbols by default. Allow the cdylib to resolve _Py* lazily
    // so `cargo test` (which links the cdylib even though it only runs the
    // rlib test harness) builds on macOS. Linux shared libraries allow
    // undefined symbols by default, so nothing is needed there.
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "macos" {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-undefined,dynamic_lookup");
    }
}
