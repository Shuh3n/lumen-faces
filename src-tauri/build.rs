fn main() {
    // `tauri::generate_context!` needs the frontend folder to exist even when the UI has
    // not been built yet (plain `cargo test` / `cargo build`). `pnpm build` fills it.
    let dist = std::path::Path::new("../ui/dist");
    if !dist.exists() {
        let _ = std::fs::create_dir_all(dist);
    }
    tauri_build::build();
}
