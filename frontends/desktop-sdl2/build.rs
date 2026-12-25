fn main() {
    // sdl2-sys 0.37 static-link on Windows omits advapi32 (RegOpenKeyExW / RegQueryValueExW / RegCloseKey).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-lib=advapi32");
    }
}
