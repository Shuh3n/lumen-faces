"""Make an ONNX model's batch dimension fixed, to work around a DirectML bug.

M0 found that AuraFace fails on DirectML for batch > 1 (the final BatchNormalization
over a 2D [N, 512] tensor raises 80070057). This script rewrites the model with a
fixed batch size. The engine then pads partial batches with zeros and discards the
padded outputs.

Usage:
    python scripts/fix_batch.py models/auraface_glintr100_fp16.onnx \
        models/auraface_glintr100_fp16_b8.onnx [--batch 8] [--fold-bn]

--fold-bn additionally rewrites every BatchNormalization whose input is 2D (the final
`features` BN) as Mul + Add with constants folded from the inference statistics. Use it
only if the plain fixed-batch model still fails on DirectML.

Also verifies the result against the source model on CPU with random inputs
(cosine similarity must be >= 0.999) unless --no-verify is given.

Requires: pip install onnx onnxruntime numpy
"""

import argparse
import sys
from pathlib import Path

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper


def set_fixed_batch(model: onnx.ModelProto, batch: int) -> None:
    for vi in list(model.graph.input) + list(model.graph.output):
        dims = vi.type.tensor_type.shape.dim
        if len(dims) > 0:
            dims[0].ClearField("dim_param")
            dims[0].dim_value = batch
    # Stale intermediate shapes still say batch 1 / dynamic: drop and re-infer.
    del model.graph.value_info[:]


def fold_final_batchnorm(model: onnx.ModelProto) -> int:
    """Rewrites BatchNormalization nodes fed by Gemm (2D tensors) as Mul + Add."""
    graph = model.graph
    inits = {i.name: i for i in graph.initializer}
    producers = {o: n for n in graph.node for o in n.output}
    new_nodes = []
    folded = 0
    for node in graph.node:
        src = producers.get(node.input[0]) if node.op_type == "BatchNormalization" else None
        if src is None or src.op_type != "Gemm":
            new_nodes.append(node)
            continue
        eps = next((a.f for a in node.attribute if a.name == "epsilon"), 1e-5)
        scale, bias, mean, var = (numpy_helper.to_array(inits[n]).astype(np.float64) for n in node.input[1:5])
        mul = scale / np.sqrt(var + eps)
        add = bias - mean * mul
        base = node.output[0]
        dtype = inits[node.input[1]].data_type
        np_dtype = np.float16 if dtype == TensorProto.FLOAT16 else np.float32
        mul_name, add_name, mid = f"{base}_fold_mul", f"{base}_fold_add", f"{base}_fold_mid"
        graph.initializer.extend(
            [
                numpy_helper.from_array(mul.astype(np_dtype), mul_name),
                numpy_helper.from_array(add.astype(np_dtype), add_name),
            ]
        )
        new_nodes.append(helper.make_node("Mul", [node.input[0], mul_name], [mid]))
        new_nodes.append(helper.make_node("Add", [mid, add_name], [node.output[0]]))
        folded += 1
    del graph.node[:]
    graph.node.extend(new_nodes)
    return folded


def verify(src: Path, dst: Path, batch: int) -> float:
    import onnxruntime as ort

    a = ort.InferenceSession(str(src), providers=["CPUExecutionProvider"])
    b = ort.InferenceSession(str(dst), providers=["CPUExecutionProvider"])
    name = a.get_inputs()[0].name
    x = np.random.default_rng(7).uniform(-1.0, 1.0, (batch, 3, 112, 112)).astype(np.float32)
    ya = a.run(None, {name: x})[0]
    yb = b.run(None, {name: x})[0]
    assert ya.shape == yb.shape == (batch, 512), (ya.shape, yb.shape)
    cos = (ya * yb).sum(1) / (np.linalg.norm(ya, axis=1) * np.linalg.norm(yb, axis=1))
    return float(cos.min())


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("src", type=Path)
    p.add_argument("dst", type=Path)
    p.add_argument("--batch", type=int, default=8)
    p.add_argument("--fold-bn", action="store_true")
    p.add_argument("--no-verify", action="store_true")
    args = p.parse_args()

    model = onnx.load(str(args.src))
    set_fixed_batch(model, args.batch)
    if args.fold_bn:
        print(f"folded {fold_final_batchnorm(model)} BatchNormalization node(s) into Mul+Add")
    model = onnx.shape_inference.infer_shapes(model)
    onnx.save(model, str(args.dst))
    print(f"{args.src.name} -> {args.dst.name} (batch {args.batch})")

    if not args.no_verify:
        worst = verify(args.src, args.dst, args.batch)
        print(f"min cosine vs source on random inputs: {worst:.6f}")
        if worst < 0.999:
            print("FAILED: cosine below 0.999", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
