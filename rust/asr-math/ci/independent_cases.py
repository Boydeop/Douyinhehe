"""Migration-only, exact independent frontend cases; no Qt, torch or audio service.

Keep the review's 55 normalized-S16 cases and 12 config cases unchanged, then
append three explicit public-PCM NaN/infinity cases. Each original runs twice
from a fresh FeatureExtractor. Native sees only input PCM, configuration and the
explicitly pinned BLAS asset, never an original tensor. NaN payload bits count.
"""
from __future__ import annotations

import argparse
import hashlib
import importlib.metadata
import inspect
import json
import os
from pathlib import Path
import subprocess

FEATURE_EXTRACTOR_SHA256 = "e403966dbc592a53695eea2aea24fa60bab50ef6755e0076b311f907be7a397c"


class HarnessError(RuntimeError):
    pass


def digest(path):
    result = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            result.update(chunk)
    return result.hexdigest()


def annotation(message):
    text = str(message)[-3000:]
    text = text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
    print("::error title=Independent ASR math::" + text, flush=True)


def cases(np):
    """The exact input order/seed used by the original independent review."""
    rng = np.random.default_rng(936541)
    configurations = [{}, {"feature_size": 1}, {"feature_size": 2},
                      {"n_fft": 401}, {"n_fft": 3, "hop_length": 160}]
    result = []
    for index, config in enumerate(configurations):
        for count in [0, 1, 5, 40, 80, 159, 160, 161, 319, 320, 1000]:
            pcm = (rng.integers(-32768, 32768, size=count, dtype=np.int16)
                   .astype("f4") / np.float32(32768)).astype("f4")
            result.append((f"pcm-config-{index:02d}-samples-{count:04d}",
                           "normalized-s16", config, pcm))
    configurations = [
        {"chunk_length": 0}, {"feature_size": 0}, {"sampling_rate": 0},
        {"hop_length": 0}, {"n_fft": 0},
    ]
    configurations += [
        {"feature_size": mel, "sampling_rate": rate, "n_fft": fft}
        for mel, rate, fft in [(1, 16000, 400), (3, 44100, 511),
                              (17, 11025, 257), (81, 48000, 1024),
                              (127, 16000, 401), (129, 22050, 399),
                              (200, 44100, 1024)]
    ]
    for index, config in enumerate(configurations):
        result.append((f"config-boundary-{index:02d}", "config-boundary", config,
                       np.array([0., .25, -.25] * 200, dtype="f4")))
    for name, value in [("nan", np.nan), ("positive-infinity", np.inf),
                        ("negative-infinity", -np.inf)]:
        result.append(("public-pcm-" + name, "nonfinite-public-pcm", {},
                       np.array([value], dtype="f4")))
    return result


def original(np, extractor_type, config, pcm):
    extractor = None
    outcome = {}
    try:
        extractor = extractor_type(**config)
        outcome["tensor"] = extractor(pcm.copy())
    except Exception as error:
        outcome["error"] = {"kind": type(error).__name__, "message": str(error)}
    if extractor is not None:
        outcome["filters"] = extractor.mel_filters.copy()
        outcome["hann"] = np.hanning(extractor.n_fft + 1)[:-1].astype("f4").reshape(1, -1)
    return outcome


def bits(np, expected, actual):
    detail = {"expected_shape": list(expected.shape), "actual_shape": list(actual.shape),
              "expected_sha256": hashlib.sha256(expected.tobytes()).hexdigest(),
              "actual_sha256": hashlib.sha256(actual.tobytes()).hexdigest()}
    if expected.shape != actual.shape:
        return False, detail
    left = np.ascontiguousarray(expected).view("u4")
    right = np.ascontiguousarray(actual).view("u4")
    locations = np.argwhere(left != right)
    detail["different_bits"] = int(len(locations))
    detail["first_differences"] = [
        {"index": [int(x) for x in index],
         "expected_bits": int(left[tuple(index)]), "actual_bits": int(right[tuple(index)])}
        for index in locations[:8]
    ]
    return not len(locations), detail


def native(np, args, mode, directory, config_path, pcm_path):
    target = directory / ("native-" + mode + ".bin")
    target.unlink(missing_ok=True)
    command = [str(args.binary), "--mode", mode, "--config", str(config_path),
               "--output", str(target)]
    if mode == "features":
        command += ["--input", str(pcm_path), "--blas", str(args.blas),
                    "--blas-sha", args.blas_sha]
    result = subprocess.run(command, capture_output=True, text=True,
                            timeout=90, check=False, encoding="utf-8", errors="replace")
    lines = result.stdout.splitlines()
    try:
        metadata = json.loads(lines[-1]) if lines else None
    except (ValueError, TypeError) as error:
        raise HarnessError("Invalid native JSON: " + result.stdout[-3000:]) from error
    if not isinstance(metadata, dict):
        raise HarnessError("Missing native result: " + result.stderr[-3000:])
    is_error = "error" in metadata
    if (result.returncode == 0) == is_error:
        raise HarnessError(f"Native status/result mismatch ({result.returncode}): {metadata}")
    if is_error:
        error = metadata["error"]
        if (not isinstance(error, dict) or set(error) != {"kind", "message"}
                or not all(isinstance(error[key], str) for key in error)):
            raise HarnessError("Malformed native error")
        if target.exists():
            raise HarnessError("Native error left an output tensor")
        return {"error": error, "metadata": metadata}
    rows, columns = metadata.get("rows"), metadata.get("columns")
    if type(rows) is not int or type(columns) is not int or min(rows, columns) < 0:
        raise HarnessError("Invalid native tensor dimensions")
    if not target.is_file() or target.stat().st_size != rows * columns * 4:
        raise HarnessError("Missing/new native tensor size does not match dimensions")
    tensor = np.fromfile(target, dtype="<f4").reshape(rows, columns)
    return {"tensor": tensor, "metadata": metadata}


def verify_case(np, extractor_type, args, item):
    name, family, config, pcm = item
    directory = args.output / name
    directory.mkdir(parents=True, exist_ok=True)
    config_path, pcm_path = directory / "config.json", directory / "input-f32.bin"
    config_path.write_text(json.dumps(config), encoding="utf-8")
    pcm.astype("<f4").tofile(pcm_path)
    first = original(np, extractor_type, config, pcm)
    second = original(np, extractor_type, config, pcm)
    report = {"name": name, "family": family, "config": config,
              "samples": int(pcm.size), "pcm_sha256": digest(pcm_path)}
    expected_error = first.get("error")
    if expected_error is not None:
        stable = expected_error == second.get("error")
    else:
        stable = "tensor" in second and bits(np, first["tensor"], second["tensor"])[0]
    report["original_stable"] = bool(stable)
    actual = native(np, args, "features", directory, config_path, pcm_path)
    report["native_metadata"] = actual["metadata"]
    if expected_error is not None:
        report["original_error"] = expected_error
        exact = actual.get("error") == expected_error
        report["exact_error"] = exact
    elif "tensor" not in actual:
        exact = False
        report["unexpected_native_error"] = actual["error"]
    else:
        exact, report["tensor"] = bits(np, first["tensor"], actual["tensor"])
        # Save reference tensors only after the native child has finished.
        first["tensor"].tofile(directory / "original-features.bin")
    report["stages"] = {}
    for mode in ["filters", "hann"]:
        if mode not in first:
            continue  # Original constructor failed; no such stage exists.
        stage_stable = mode in second and bits(np, first[mode], second[mode])[0]
        actual = native(np, args, mode, directory, config_path, pcm_path)
        if "tensor" not in actual:
            raise HarnessError(f"Native {mode} failed unexpectedly: {actual['error']}")
        stage_exact, detail = bits(np, first[mode], actual["tensor"])
        detail["original_stable"] = bool(stage_stable)
        report["stages"][mode] = detail
        exact = exact and stage_exact and stage_stable
        first[mode].tofile(directory / ("original-" + mode + ".bin"))
    report["passed"] = bool(stable and exact)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ["binary", "blas", "output"]:
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--blas-sha", help="Explicit trusted native asset SHA; default is ASSETS.json Linux pin")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    report_path = args.output / "report.json"
    report_path.unlink(missing_ok=True)
    report = {"schema": "douyinhehe/asr-independent-cases@1", "passed": False,
              "comparison": "exact float32 shapes/bits and error kind/message; original twice; no tolerance",
              "planned_cases": 70, "cases": []}
    try:
        args.binary = args.binary.resolve(strict=True)
        args.blas = args.blas.resolve(strict=True)
        if not args.binary.is_file() or not args.blas.is_file():
            raise HarnessError("Binary and BLAS must be regular files")
        assets = json.loads((Path(__file__).resolve().parents[1] / "ASSETS.json").read_text(encoding="utf-8"))
        if args.blas_sha is None:
            args.blas_sha = assets["linux_x86_64"]["native_sha256"]
        actual_sha = digest(args.blas)
        if actual_sha != args.blas_sha:
            raise HarnessError("Native BLAS does not match the explicitly trusted asset digest")
        import numpy as np
        from faster_whisper.feature_extractor import FeatureExtractor
        report["packages"] = {name: importlib.metadata.version(name) for name in ["numpy", "faster-whisper"]}
        if report["packages"] != {"numpy": "2.5.5", "faster-whisper": "1.2.1"}:
            raise HarnessError("Reference must be unchanged NumPy 2.5.5 / FasterWhisper 1.2.1")
        original_source_sha = digest(inspect.getfile(FeatureExtractor))
        if original_source_sha != FEATURE_EXTRACTOR_SHA256:
            raise HarnessError("Original FeatureExtractor source does not match the unchanged reference")
        report["provenance"] = {"native_binary_sha256": digest(args.binary),
                                "native_blas_sha256": actual_sha,
                                "independent_driver_sha256": digest(__file__),
                                "original_feature_extractor_sha256": original_source_sha,
                                "numpy_disabled": os.environ.get("NPY_DISABLE_CPU_FEATURES", "")}
        failed = 0
        for item in cases(np):
            try:
                result = verify_case(np, FeatureExtractor, args, item)
            except Exception as error:
                result = {"name": item[0], "family": item[1], "config": item[2],
                          "passed": False, "harness_error": {"kind": type(error).__name__, "message": str(error)[-3000:]}}
            report["cases"].append(result)
            if not result["passed"]:
                failed += 1
                if failed <= 8:
                    annotation(json.dumps(result, ensure_ascii=False))
        report["completed_cases"] = len(report["cases"])
        report["failed_cases"] = failed
        report["tensor_cases"] = sum("tensor" in case for case in report["cases"])
        report["error_cases"] = sum("original_error" in case for case in report["cases"])
        report["passed"] = report["completed_cases"] == report["planned_cases"] and failed == 0
    except Exception as error:
        report["harness_error"] = {"kind": type(error).__name__, "message": str(error)[-3000:]}
        annotation(json.dumps(report["harness_error"], ensure_ascii=False))
    report_path.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(json.dumps({key: report.get(key) for key in ["passed", "planned_cases", "completed_cases", "tensor_cases", "error_cases", "failed_cases"]}), flush=True)
    print("Report:", report_path, flush=True)
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
