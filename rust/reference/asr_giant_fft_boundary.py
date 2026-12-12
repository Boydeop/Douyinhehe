"""Migration-only paired giant-FFT boundary checks; never runs in the product."""
import argparse
import hashlib
import inspect
import importlib.metadata
import json
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("binary", "blas", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--blas-sha", help="Explicit trusted native asset SHA256")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    if args.blas_sha:
        assert hashlib.sha256(args.blas.read_bytes()).hexdigest() == args.blas_sha
    import numpy as np
    from faster_whisper.feature_extractor import FeatureExtractor
    source_sha = hashlib.sha256(Path(inspect.getfile(FeatureExtractor)).read_bytes()).hexdigest()
    assert np.__version__ == "2.5.5" and importlib.metadata.version("faster-whisper") == "1.2.1"
    assert source_sha == "e403966dbc592a53695eea2aea24fa60bab50ef6755e0076b311f907be7a397c"

    def original(config):
        try:
            extractor = FeatureExtractor(**config)
        except Exception as error:
            failure = {"error": {"kind": type(error).__name__, "message": str(error)}}
            return {"filters": failure, "features": failure}
        filters = {"shape": list(extractor.mel_filters.shape),
                   "bytes": extractor.mel_filters.tobytes().hex()}
        try:
            tensor = extractor(np.zeros(1, dtype="f4"))
            result = {"shape": list(tensor.shape), "bytes": tensor.tobytes().hex()}
        except Exception as error:
            result = {"error": {"kind": type(error).__name__, "message": str(error)}}
        return {"filters": filters, "features": result}

    def native(mode, config_path, output):
        command = [str(args.binary.resolve()), "--mode", mode,
                   "--config", str(config_path), "--output", str(output),
                   "--blas", str(args.blas.resolve()), "--input", str(pcm)]
        if args.blas_sha:
            command.extend(["--blas-sha", args.blas_sha])
        process = subprocess.run(command, text=True, capture_output=True, timeout=30)
        metadata = json.loads(process.stdout.splitlines()[-1])
        if "error" in metadata:
            assert process.returncode == 1 and not output.exists(), process.stderr
            return metadata
        assert process.returncode == 0 and output.is_file(), process.stderr
        return {"shape": [metadata["rows"], metadata["columns"]],
                "bytes": output.read_bytes().hex()}

    pcm = args.output / "one-zero-f32.bin"
    pcm.write_bytes(np.zeros(1, dtype="f4").tobytes())
    limit = 1 << 63
    # Bin-count midpoint and neighbouring integers, plus signed endpoint.
    stops = [limit - 514, limit - 513, limit - 512, limit - 511,
             limit - 1, limit]
    rows = []
    for stop in stops:
        for parity in (0, 1):
            for features in (0, 1, 80, (1 << 64) - 1):
                config = {"n_fft": 2 * (stop - 1) + parity, "feature_size": features}
                index = len(rows)
                config_path = args.output / f"config-{index:02d}.json"
                config_path.write_text(json.dumps(config))
                first, second = original(config), original(config)
                assert first == second, (config, "unstable original")
                actual = {mode: native(mode, config_path, args.output / f"native-{index}-{mode}.bin")
                          for mode in ("filters", "features")}
                rows.append({"config": config, "original_stable": True,
                             "original": first, "native": actual, "passed": first == actual})
    report = {"schema": "douyinhehe/asr-giant-fft-boundary@1", "cases": rows,
              "passed": all(row["passed"] for row in rows),
              "numpy_version": np.__version__,
              "trusted_blas_sha256": args.blas_sha,
              "source_sha256": source_sha,
              "binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
              "driver_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}
    (args.output / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps({"passed": report["passed"], "cases": len(rows),
                      "failed": sum(not row["passed"] for row in rows)}))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
