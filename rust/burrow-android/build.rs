//! Links libxkbcommon statically into libburrow_host.so on Android (Smithay's keyboard needs
//! it; the NDK has none). Built by native/build-xkbcommon-android.sh; override the directory
//! with BURROW_XKBCOMMON_LIB.
fn main() {
    println!("cargo:rerun-if-env-changed=BURROW_XKBCOMMON_LIB");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }
    let dir = std::env::var("BURROW_XKBCOMMON_LIB").unwrap_or_else(|_| {
        let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        format!("{manifest}/../../build/android/xkbcommon/lib")
    });
    let lib = std::path::Path::new(&dir).join("libxkbcommon.a");
    if !lib.exists() {
        panic!(
            "{} is missing: run native/build-xkbcommon-android.sh first",
            lib.display()
        );
    }
    println!("cargo:rerun-if-changed={}", lib.display());
    // Only the static archive is in this directory, so -lxkbcommon links it statically.
    println!("cargo:rustc-link-search=native={dir}");
}
