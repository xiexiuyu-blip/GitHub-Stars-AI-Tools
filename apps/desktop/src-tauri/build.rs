fn main() {
    println!("cargo:rustc-check-cfg=cfg(win01_native_credentials)");
    println!("cargo:rustc-check-cfg=cfg(macos_native_credentials)");
    tauri_build::build()
}
