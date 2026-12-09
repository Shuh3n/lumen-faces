//! M0 spike: face detection + embedding on ONNX Runtime (CPU / DirectML).

pub mod align;
pub mod embed;
pub mod engine;
pub mod metrics;
pub mod yunet;

#[cfg(test)]
pub(crate) mod testing {
    use std::path::PathBuf;

    /// Returns the model path, or `None` (after printing a notice) when it is not on disk.
    pub fn model(name: &str) -> Option<PathBuf> {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../models")
            .join(name);
        if p.exists() {
            Some(p)
        } else {
            eprintln!("skipping: model file missing: {}", p.display());
            None
        }
    }
}
