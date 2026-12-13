"""Compare the same inputs against unchanged Python and native Rust, with no saved answers."""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
import random
import struct
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "src"))
from douyinhehe.affiliate import Metrics


def decode(value):
    """Explicit test transport; plain application JSON does not pass through this codec."""
    if isinstance(value, list):
        return [decode(item) for item in value]
    if not isinstance(value, dict):
        return value
    if len(value) == 1:
        key, item = next(iter(value.items()))
        if key == "$int":
            return int(item)
        if key == "$num":
            return {"NaN": float("nan"), "Infinity": float("inf"),
                    "-Infinity": float("-inf"), "-0": -0.0}[item]
        if key == "$dict":
            return {decode(k): decode(v) for k, v in item}
        if key == "$tuple":
            return tuple(decode(v) for v in item)
        if key == "$set":
            return set(decode(v) for v in item)
        if key == "$bytes":
            return bytes(item)
        if key == "$path":
            return Path(item)
        if key == "$utf16":
            return b"".join(n.to_bytes(2, "little") for n in item).decode("utf-16-le", "surrogatepass")
        if key == "$codepoints":
            return "".join(map(chr, item))
    return {k: decode(v) for k, v in value.items()}


def encode(value):
    if isinstance(value, dict):
        return {"$dict": [[encode(k), encode(v)] for k, v in value.items()]}
    if isinstance(value, list):
        return [encode(v) for v in value]
    if isinstance(value, int) and not isinstance(value, bool) and not -(2**63) <= value < 2**64:
        return {"$int": str(value)}
    if isinstance(value, float):
        if math.isnan(value):
            return {"$num": "NaN"}
        if math.isinf(value):
            return {"$num": "Infinity" if value > 0 else "-Infinity"}
        if value == 0 and math.copysign(1, value) < 0:
            return {"$num": "-0"}
    return value


def normalized(value):
    if isinstance(value, float):
        return ("float", struct.pack(">d", value).hex())
    if isinstance(value, dict):
        return ("dict", [(normalized(k), normalized(v)) for k, v in value.items()])
    if isinstance(value, (list, tuple)):
        return (type(value).__name__, [normalized(v) for v in value])
    if isinstance(value, set):
        return ("set", sorted((normalized(v) for v in value), key=repr))
    return (type(value).__name__, value)


def original(request):
    value = decode(request["value"]) if request["mode"] == "transport" else request["value"]
    before = normalized(value)
    try:
        answer = {"ok": Metrics(**value).as_dict()}
    except Exception as error:
        answer = {"error": {"kind": type(error).__name__, "message": str(error)}}
    if normalized(value) != before:
        raise AssertionError("original mutated the input")
    return answer


def cases(count):
    fixture = Path(__file__).with_name("metrics_cases.json")
    recorded = json.loads(fixture.read_text(encoding="utf-8"))
    if len(recorded) != 331:
        raise AssertionError("existing 331-input corpus changed size")
    for value in recorded:
        yield {"mode": "transport", "value": value}
    for field in ("views", "clicks", "orders", "commission"):
        for literal in ({"$int": "1"}, {"$num": "NaN"}, {"$tuple": []}, None, []):
            value = {"views": 1000, "clicks": 10, "orders": 1, "commission": 1.0}
            value[field] = literal
            yield {"mode": "plain", "value": value}
    for value in ({}, {"$tuple": []}, {"views": True, "clicks": False, "orders": False, "commission": False},
                  {"views": 2**2000, "clicks": 2**1999, "orders": 1, "commission": 2.675}):
        yield {"mode": "plain", "value": value}
    rng = random.Random(912)
    for _ in range(count):
        counters = [rng.randrange(2 ** rng.randrange(1, 2000)) if rng.randrange(2)
                    else abs(struct.unpack("d", rng.randbytes(8))[0]) for _ in range(3)]
        views, clicks, orders = counters
        if not isinstance(clicks, float) or not math.isnan(clicks):
            if orders > clicks:
                clicks, orders = orders, clicks
        commission = (abs(struct.unpack("d", rng.randbytes(8))[0]) if rng.randrange(2)
                      else rng.randrange(2 ** rng.randrange(1, 900)))
        yield {"mode": "transport", "value": encode(dict(views=views, clicks=clicks, orders=orders,
                                                         commission=commission))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--count", type=int, default=2000)
    args = parser.parse_args()
    if args.count < 0:
        parser.error("--count must be nonnegative")
    inputs = list(cases(args.count))
    result = subprocess.run([str(args.binary.resolve())],
                            input="".join(json.dumps(item, ensure_ascii=True, allow_nan=False) + "\n"
                                          for item in inputs),
                            text=True, encoding="utf-8", capture_output=True, check=True)
    actual = [json.loads(line) for line in result.stdout.split("\n") if line]
    if len(actual) != len(inputs):
        raise AssertionError(f"native returned {len(actual)} results for {len(inputs)} inputs")
    failures = []
    for index, (request, after) in enumerate(zip(inputs, actual), 1):
        before = original(request)
        if normalized(before) != normalized(original(request)):
            raise AssertionError(f"original unstable at case {index}")
        if "ok" in after:
            after = {"ok": decode(after["ok"])}
        if normalized(before) != normalized(after):
            failures.append({"case": index, "input": request, "original": repr(before), "rust": repr(after)})
    for failure in failures[:8]:
        print(json.dumps(failure, ensure_ascii=True))
    print(f"{len(inputs) - len(failures)}/{len(inputs)} exact matches; "
          f"{len(failures)} differences; original recomputed twice per case.")
    return bool(failures)


if __name__ == "__main__":
    raise SystemExit(main())
