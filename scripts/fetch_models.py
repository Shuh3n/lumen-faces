"""Fetch the ONNX models into models/ and verify them against models/models.sha256.

Usage (from the repo root):
    python scripts/fetch_models.py [--models-dir models] [--check]

1. Downloads each upstream model from Hugging Face (skipped when the file is already
   there with the right SHA-256) and verifies its SHA-256.
2. Builds the derived AuraFace FP16 models with scripts/convert_fp16.py and
   scripts/fix_batch.py (needs `pip install -r scripts/requirements.txt`) and verifies
   them against the exact SHA-256 in models.sha256. The conversion is deterministic
   with the pinned versions; fix_batch.py also checks the result numerically (cosine
   similarity >= 0.999 against its source).

--check only verifies what is on disk and never downloads or converts.
Exit code 0 when every model is present and correct, 1 otherwise. Standard library only
for the download path; the conversion imports its own dependencies.
"""

import argparse
import hashlib
import os
import subprocess
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# file name -> download URL (permissive licenses only, see THIRD_PARTY_NOTICES.md)
UPSTREAM = {
    "face_detection_yunet_2023mar.onnx": "https://huggingface.co/opencv/face_detection_yunet/resolve/main/face_detection_yunet_2023mar.onnx",
    "face_recognition_sface_2021dec.onnx": "https://huggingface.co/opencv/face_recognition_sface/resolve/main/face_recognition_sface_2021dec.onnx",
    "auraface_glintr100.onnx": "https://huggingface.co/fal/AuraFace-v1/resolve/main/glintr100.onnx",
}
FP16 = "auraface_glintr100_fp16.onnx"
FP16_B8 = "auraface_glintr100_fp16_b8.onnx"


def read_checksums(path: Path) -> dict[str, str]:
    sums = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        digest, name = line.split(None, 1)
        sums[name.strip().lstrip("*")] = digest.lower()
    return sums


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def is_good(path: Path, expected: str) -> bool:
    return path.is_file() and sha256(path) == expected


def download(url: str, dest: Path, expected: str) -> None:
    part = dest.with_name(dest.name + ".part")
    print(f"  downloading {url}")
    request = urllib.request.Request(url, headers={"User-Agent": "lumen-faces-fetch-models"})
    with urllib.request.urlopen(request, timeout=60) as response, part.open("wb") as out:
        while chunk := response.read(1 << 20):
            out.write(chunk)
    actual = sha256(part)
    if actual != expected:
        part.unlink()
        raise SystemExit(f"{dest.name}: SHA-256 mismatch (got {actual}, expected {expected})")
    part.replace(dest)


def run_script(script: str, *args: Path) -> None:
    env = {**os.environ, "PYTHONWARNINGS": "ignore"}
    result = subprocess.run(
        [sys.executable, str(ROOT / "scripts" / script), *map(str, args)],
        capture_output=True,
        text=True,
        env=env,
    )
    if result.returncode != 0:
        sys.stderr.write(result.stdout + result.stderr)
        raise SystemExit(f"{script} failed (is `pip install -r scripts/requirements.txt` done?)")
    # fix_batch.py prints its numeric check on the last line.
    print("   ", result.stdout.strip().splitlines()[-1])


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--models-dir", type=Path, default=ROOT / "models")
    parser.add_argument("--check", action="store_true", help="only verify, never download or convert")
    args = parser.parse_args()

    models = args.models_dir
    models.mkdir(parents=True, exist_ok=True)
    sums = read_checksums(ROOT / "models" / "models.sha256")
    expected_files = [*UPSTREAM, FP16, FP16_B8]
    missing_sums = [name for name in expected_files if name not in sums]
    if missing_sums:
        raise SystemExit(f"models.sha256 has no checksum for: {', '.join(missing_sums)}")

    if not args.check:
        for name, url in UPSTREAM.items():
            if is_good(models / name, sums[name]):
                print(f"ok      {name}")
            else:
                print(f"fetch   {name}")
                download(url, models / name, sums[name])
        if not is_good(models / FP16, sums[FP16]):
            print(f"convert {FP16}")
            run_script("convert_fp16.py", models / "auraface_glintr100.onnx", models / FP16)
        if not is_good(models / FP16_B8, sums[FP16_B8]):
            print(f"convert {FP16_B8}")
            run_script("fix_batch.py", models / FP16, models / FP16_B8)

    bad = [name for name in expected_files if not is_good(models / name, sums[name])]
    for name in expected_files:
        print(f"{'FAILED' if name in bad else 'ok':7} {name}")
    return 1 if bad else 0


if __name__ == "__main__":
    raise SystemExit(main())
