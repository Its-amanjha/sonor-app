//! Puts the app icon into `sonor.exe`, for Explorer, the taskbar and the window.

fn main() {
    println!("cargo:rerun-if-changed=icon/sonor.ico");
    embed_resource::compile("icon/sonor.rc", embed_resource::NONE).manifest_required().expect("the app icon");
}
