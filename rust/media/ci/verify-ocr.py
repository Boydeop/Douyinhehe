"""Read-only comparison: unchanged Python pipeline twice, immutable corpus, native Rust pipeline.

This is migration evidence, not a production runtime. No baseline case is written or normalized.
"""
from __future__ import annotations
import argparse
import hashlib
import importlib.metadata
import json
import os
from pathlib import Path
import platform
import subprocess
import sys

MODEL_SHA = {
    "PP-OCRv6_det_small.onnx": "090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f",
    "ch_ppocr_mobile_v2.0_cls_mobile.onnx": "e47acedf663230f8863ff1ab0e64dd2d82b838fceb5957146dab185a89d6215c",
    "PP-OCRv6_rec_small.onnx": "6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884",
}

def digest(path: Path) -> str:
    value = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            value.update(chunk)
    return value.hexdigest()

def annotate(message: str) -> None:
    message = message[:1800].replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
    print(f"::error title=Native OCR parity::{message}", flush=True)

def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--models", type=Path)
    parser.add_argument("--runtime", type=Path)
    args = parser.parse_args()
    import cv2
    import numpy as np
    import onnxruntime
    import rapidocr
    from PIL import Image
    from douyinhehe.ocr_support import _engine, detect_chinese_boxes
    root = Path(__file__).resolve().parents[3]
    corpus = root / "rust/reference/media/ocr"
    models = args.models or Path(rapidocr.__file__).resolve().parent / "models"
    candidates = list((Path(onnxruntime.__file__).resolve().parent / "capi").glob("libonnxruntime.so*"))
    runtime = args.runtime or (candidates[0] if candidates else Path(onnxruntime.__file__).resolve().parent / "capi/onnxruntime.dll")
    versions = {name: importlib.metadata.version(name) for name in ("rapidocr", "onnxruntime", "opencv-python-headless", "Pillow", "numpy", "pyclipper", "shapely")}
    expected_versions = {"rapidocr":"3.10.0", "onnxruntime":"1.32.0", "opencv-python-headless":"5.1.0.95", "Pillow":"12.3.0", "numpy":"2.5.5", "pyclipper":"1.4.0", "shapely":"2.2.0"}
    if any(versions[name] != version for name,version in expected_versions.items()):
        raise RuntimeError(f"Original engine versions changed: {versions}")
    hashes = {name:digest(models/name) for name in MODEL_SHA}
    if hashes != MODEL_SHA:
        raise RuntimeError("Pinned model asset checksum mismatch")
    cases = json.loads((corpus / "cases.json").read_text(encoding="utf-8"))
    requests = [{"op":"ocr", "frame":str(corpus/case["file"]), "models":str(models), "runtime":str(runtime)} for case in cases]
    child = subprocess.run([str(args.binary.resolve())], input="".join(json.dumps(r)+"\n" for r in requests), text=True, encoding="utf-8", capture_output=True, timeout=240, check=False)
    actual = [json.loads(line) for line in child.stdout.splitlines()]
    if child.returncode or len(actual) != len(cases):
        raise RuntimeError(f"Native oracle failed ({child.returncode}); {child.stderr[-1800:]}")
    engine = _engine()
    results = []
    for case,native in zip(cases,actual):
        frame = corpus/case["file"]
        with Image.open(frame) as image:
            image = image.convert("RGB")
            def original():
                result = engine(image)
                return [] if result is None or result.boxes is None else [
                    {"corners":np.asarray(box).tolist(), "text":str(text), "confidence":float(confidence)}
                    for box,text,confidence in zip(result.boxes,result.txts,result.scores)
                ]
            first,second = original(),original()
        regions = [list(rect) for rect in detect_chinese_boxes(frame)]
        result = {"file":case["file"], "sha256":digest(frame), "original_stable":first == second,
                  "original_matches_recording":first == case["detections"],
                  "original_masks_match_recording":regions == case["regions"],
                  "native_matches_recording":native.get("ok") == case["detections"],
                  "native_matches_original":native.get("ok") == first,
                  "expected":case["detections"], "original":first, "native":native}
        result["passed"] = all(result[key] for key in ("original_stable", "original_matches_recording", "original_masks_match_recording", "native_matches_recording", "native_matches_original"))
        results.append(result)
        print(case["file"], "PASS" if result["passed"] else "FAIL", flush=True)
        if not result["passed"]:
            annotate(f"{case['file']}: original stability/recording/native comparison failed; see uploaded exact report")
    report = {"commit":subprocess.check_output(["git","rev-parse","HEAD"],cwd=root,text=True).strip(),
              "platform":platform.platform(), "python":platform.python_version(), "versions":versions,
              "models_sha256":hashes, "runtime_sha256":digest(runtime), "native_binary_sha256":digest(args.binary),
              "corpus_sha256":digest(corpus/"cases.json"), "cases":results,
              "passed":sum(r["passed"] for r in results), "total":len(results),
              "comparison":"exact; no tolerance, normalization, known differences or skipped cases"}
    args.report.parent.mkdir(parents=True,exist_ok=True)
    args.report.write_text(json.dumps(report,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    return 0 if report["passed"] == report["total"] else 1

if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as error:
        annotate(f"{type(error).__name__}: {error}")
        raise
