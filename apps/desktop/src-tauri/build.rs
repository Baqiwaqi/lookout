fn main() {
    println!("cargo:rerun-if-changed=../webview/dist");
    tauri_build::build()
}
