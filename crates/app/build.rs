//! Gives the Windows program its icon.

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/woofmusic.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../../packaging/windows/woofmusic.ico")
        .compile()
        .expect("the Windows SDK's resource compiler runs");
}
