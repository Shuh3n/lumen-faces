//! Lumen Faces ONNX/image adapter: implements the `FaceEngine` and `PhotoDecoder` ports.
//!
//! Modules: [`decode`] (photos to RGB), [`detect`] (YuNet), [`align`] (5-point warp),
//! [`recognize`] (embedding models), [`engine`] (the `FaceEngine` adapter), [`session`] and
//! [`error`] (ONNX Runtime plumbing).

pub mod align;
pub mod decode;
pub mod detect;
pub mod engine;
pub mod error;
pub mod recognize;
pub mod resize;
pub mod session;

pub use decode::{FastPhotoDecoder, JpegBackend};
pub use engine::{EngineConfig, OnnxFaceEngine};
pub use recognize::Recognizer;
pub use session::{ActiveTarget, ExecutionTarget};
