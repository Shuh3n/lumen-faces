//! Lumen Faces core: domain model and use cases. Pure: no filesystem, SQLite,
//! ONNX or network. Adapters implement the traits in [`ports`].

pub mod calibration;
pub mod content_key;
pub mod disk;
pub mod enrollment;
pub mod export;
pub mod face;
pub mod ids;
pub mod matching;
pub mod photo;
pub mod ports;
pub mod processing;
pub mod rematch;
pub mod review;
pub mod thresholds;
pub mod unnamed;

#[cfg(any(test, feature = "testing"))]
pub mod testing;
