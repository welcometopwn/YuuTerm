fn main() {
    println!("cargo:rerun-if-env-changed=GITHUB_ACTIONS");
    let windows =
        tauri_build::WindowsAttributes::new().append_rc_content(include_str!("sign-in.rc"));
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("build YuuTerm resources");
}
