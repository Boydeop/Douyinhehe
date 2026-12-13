"""Run the exact Linux corpus and persist each verdict as it finishes."""

import hashlib
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

from asr_ci_config import (
    AUDIO_NAMES, CASE_TIMEOUT, DIAGNOSTIC_TIMEOUT, SEED, THREADS,
    acceptance_failures, classify_case,
)


def compare(binary, evidence, model, vad, runtime, *, budget=1800):
    deadline = time.monotonic() + budget
    evidence.mkdir(parents=True, exist_ok=True)
    results = []
    with binary.open("rb") as stream:
        binary_sha256 = hashlib.file_digest(stream, "sha256").hexdigest()
    with binary.open("rb") as stream:
        binary_sha256 = hashlib.file_digest(stream, "sha256").hexdigest()

    def run(command, timeout):
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            return {"error": "comparison budget exhausted"}
        try:
            return {"returncode": subprocess.run(
                command, check=False, timeout=min(remaining, timeout)
            ).returncode}
        except subprocess.TimeoutExpired:
            return {"error": "comparison timed out"}
        except OSError as error:
            return {"error": str(error)}

    def checkpoint():
        temporary = evidence / "summary.tmp"
        temporary.write_text(json.dumps({
            "cases": results, "failures": acceptance_failures(results),
            "profile": "release", "native_binary_sha256": binary_sha256,
            "profile": "release", "native_binary_sha256": binary_sha256,
        }, indent=2) + "\n", encoding="utf-8")
        temporary.replace(evidence / "summary.json")

    checkpoint()
    for mode in ("vad", "asr"):
        for name in AUDIO_NAMES:
            folder = evidence / mode / name
            report = folder / "asr-parity.json"
            report.unlink(missing_ok=True)
            common = [
                "--rust-binary", str(binary), "--model-dir", str(model),
                "--audio", str(evidence / "audio" / f"{name}.wav"),
                "--vad-model", str(vad), "--runtime", str(runtime),
            ]
            command = [sys.executable, "rust/reference/asr_parity.py", *common,
                       "--threads", str(THREADS), "--seed", str(SEED),
                       "--output-dir", str(folder)]
            if mode == "vad":
                command.append("--vad-only")
            result = {"mode": mode, "audio": name, **run(command, CASE_TIMEOUT)}
            try:
                exact, inferred = classify_case(
                    json.loads(report.read_text(encoding="utf-8")), result.get("returncode")
                )
            except (OSError, ValueError) as error:
                exact = inferred = False
                result.setdefault("error", str(error))
            result.update(exact_parity=exact, successful_inference=inferred)
            results.append(result)
            checkpoint()
            if mode == "asr" and not exact and report.is_file():
                result["diagnostic"] = run([
                    sys.executable, "rust/reference/asr_feature_compare.py", *common,
                    "--output-dir", str(evidence / "diagnostic" / name),
                    "--original-report", str(report),
                ], DIAGNOSTIC_TIMEOUT)
                checkpoint()
    failures = acceptance_failures(results)
    if failures:
        print("::error title=Native ASR parity blocked::" + ", ".join(failures))
    return int(bool(failures))


if __name__ == "__main__":
    sys.exit(compare(
        Path(os.environ["CARGO_TARGET_DIR"]) / "release/asr_oracle", Path("asr-evidence"),
        *[Path(os.environ[name]) for name in ("ASR_MODEL_DIR", "ASR_VAD_MODEL", "ASR_ORT_LIBRARY")],
    ))
