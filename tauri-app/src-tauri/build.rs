fn main() {
    tauri_build::build();

    // Tauri links its resources only into binary targets. The library test
    // harness also imports TaskDialogIndirect and needs Common Controls v6.
    // Limit this extra linker argument to the dedicated cargo test --lib job.
    println!("cargo:rerun-if-env-changed=SHAREONELIST_TEST_LIBRARY");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some()
        && std::env::var_os("SHAREONELIST_TEST_LIBRARY").is_some()
    {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let resource = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            "resource.lib"
        } else {
            "libresource.a"
        };
        println!("cargo:rustc-link-arg={}", out.join(resource).display());
    }
}
