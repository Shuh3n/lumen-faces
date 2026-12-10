use std::path::{Path, PathBuf};

fn main() {
    // `tauri::generate_context!` needs the frontend folder to exist even when the UI has
    // not been built yet (plain `cargo test` / `cargo build`). `pnpm build` fills it.
    let dist = Path::new("../ui/dist");
    if !dist.exists() {
        let _ = std::fs::create_dir_all(dist);
    }
    stage_directml();
    tauri_build::build();
}

/// Copies `DirectML.dll` to `bundle/` so `tauri.conf.json` can list it as a resource
/// (the installer and the portable zip put it next to the exe).
///
/// `ort` downloads the DLL into its cache and copies it next to the binaries of each
/// profile. That copy is the one this build uses, so it comes first; the cache is the
/// fallback for when this script runs before `ort`'s. Missing everywhere is not fatal
/// here (plain `cargo test` does not need it): `tauri_build` fails on its own when the
/// resource is listed and absent.
fn stage_directml() {
    let staged = Path::new("bundle/DirectML.dll");
    println!("cargo:rerun-if-changed=build.rs");
    if let Some(source) = find_directml() {
        println!("cargo:rerun-if-changed={}", source.display());
        let _ = std::fs::create_dir_all("bundle");
        if let Err(e) = std::fs::copy(&source, staged) {
            println!("cargo:warning=cannot stage DirectML.dll: {e}");
        }
    } else if !staged.exists() {
        println!("cargo:warning=DirectML.dll not found yet (build lumen-engine first)");
    }
}

fn find_directml() -> Option<PathBuf> {
    // OUT_DIR = target/<profile>/build/lumen-app-<hash>/out
    let out = PathBuf::from(std::env::var_os("OUT_DIR")?);
    let profile_dir = out.ancestors().nth(3)?.join("DirectML.dll");
    if profile_dir.is_file() {
        return Some(profile_dir);
    }
    let cache = std::env::var_os("ORT_CACHE_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|d| Path::new(&d).join("ort.pyke.io")))?;
    let triple = std::env::var("TARGET").ok()?;
    std::fs::read_dir(cache.join("dfbin").join(triple))
        .ok()?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            // `ort` downloads into a `tmp.*` folder and renames it when done. A build that
            // runs in parallel must not pick up that half-finished folder.
            if entry.file_name().to_string_lossy().starts_with("tmp.") {
                return None;
            }
            let path = entry.path().join("DirectML.dll");
            let modified = path.metadata().ok()?.modified().ok()?;
            Some((modified, path))
        })
        .max()
        .map(|(_, path)| path)
}
