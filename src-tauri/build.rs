fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "bootstrap",
            "create_tab",
            "close_tab",
            "switch_tab",
            "cycle_tab",
            "navigate",
            "go_back",
            "go_forward",
            "reload",
            "set_chrome_height",
            "list_bookmarks",
            "add_bookmark",
            "remove_bookmark",
            "toggle_current_bookmark",
        ])),
    )
    .expect("failed to run tauri-build");
}
