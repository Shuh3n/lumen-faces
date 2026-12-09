//! Mapping of ONNX Runtime failures to `EngineError`.

use lumen_core::ports::EngineError;

/// Classifies an ONNX Runtime / DirectML failure message. Lost or reset GPU devices become
/// [`EngineError::DeviceLost`]; everything else is [`EngineError::Other`].
pub fn classify_message(message: &str) -> EngineError {
    const MARKERS: [&str; 8] = [
        "887a0005",
        "887a0007",
        "-2005270523", // 0x887A0005 as i32
        "-2005270521", // 0x887A0007 as i32
        "device_removed",
        "device_reset",
        "device removed",
        "device lost",
    ];
    let lower = message.to_ascii_lowercase();
    if MARKERS.iter().any(|m| lower.contains(m)) {
        EngineError::DeviceLost(message.to_owned())
    } else {
        EngineError::Other(message.to_owned())
    }
}

/// Converts any ort error (whatever its type parameter) into an `EngineError`.
pub fn from_ort<R>(context: &str, err: ort::Error<R>) -> EngineError {
    classify_message(&format!("{context}: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_lost(msg: &str) -> bool {
        matches!(classify_message(msg), EngineError::DeviceLost(_))
    }

    #[test]
    fn dxgi_device_removed_and_reset_codes_are_device_lost() {
        assert!(is_lost(
            "DmlExecutionProvider: 887A0005 The GPU device instance has been suspended"
        ));
        assert!(is_lost("failed with HRESULT 0x887a0007"));
        assert!(is_lost("error code -2005270523"));
        assert!(is_lost("error code -2005270521"));
        assert!(is_lost("DXGI_ERROR_DEVICE_REMOVED"));
        assert!(is_lost("DXGI_ERROR_DEVICE_RESET"));
    }

    #[test]
    fn device_removed_and_lost_phrases_are_device_lost_case_insensitively() {
        assert!(is_lost("The Device Removed unexpectedly"));
        assert!(is_lost("GPU device lost during Run"));
    }

    #[test]
    fn other_failures_stay_other_and_keep_their_message() {
        for msg in [
            "BatchNormalization 80070057 The parameter is incorrect",
            "file not found",
            "out of memory",
        ] {
            assert_eq!(classify_message(msg), EngineError::Other(msg.to_owned()));
        }
    }

    #[test]
    fn device_lost_keeps_original_message() {
        assert_eq!(
            classify_message("device removed"),
            EngineError::DeviceLost("device removed".to_owned())
        );
    }
}
