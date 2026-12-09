"""Convert an FP32 ONNX model to FP16 weights while keeping FP32 inputs/outputs.

Keeping I/O in FP32 means the Rust engine feeds and reads f32 tensors for both
variants, so FP16 is a drop-in swap of the model file.

Usage:
    python scripts/convert_fp16.py models/auraface_glintr100.onnx models/auraface_glintr100_fp16.onnx

Requires: pip install onnx onnxconverter-common
"""

import sys
from pathlib import Path

import onnx
from onnxconverter_common import float16


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__)
        return 2

    src, dst = Path(sys.argv[1]), Path(sys.argv[2])
    model = onnx.load(str(src))
    model_fp16 = float16.convert_float_to_float16(model, keep_io_types=True)
    onnx.save(model_fp16, str(dst))

    print(f"{src.name}: {src.stat().st_size / 1e6:.1f} MB -> {dst.name}: {dst.stat().st_size / 1e6:.1f} MB")
    return 0


if __name__ == "__main__":
    sys.exit(main())
