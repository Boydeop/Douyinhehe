"""Independent behavioral probe. No recorded answers, verdict changes or source edits.

Run from the Douyinhehe root:
PYTHONPATH=rust/affiliate-metrics-rs/python .venv/bin/python rust/domain/tests/probe_metrics.py
"""
from __future__ import annotations

import argparse
import math
import random
import struct
from collections.abc import Iterator

from affiliate_metrics_rs import metrics
from douyinhehe.affiliate import Metrics


def normalized(value):
    if isinstance(value, float):
        return ("float", "NaN" if math.isnan(value) else struct.pack("d", value).hex())
    if isinstance(value, dict):
        return [(key, normalized(item)) for key, item in value.items()]
    return (type(value).__name__, value)


def invoke(function, value):
    try:
        return ("ok", normalized(function(value)))
    except BaseException as error:
        return (type(error).__name__, str(error))


def original(value):
    return Metrics(**value).as_dict()


def cases(count: int) -> Iterator[dict]:
    # Exercise errors that default generated dicts did not reach.
    for field in ("views", "clicks", "orders", "commission"):
        for value in ({"$int": "1"}, {"$num": "NaN"}, {"$tuple": []}, b"", None):
            item = {"views": 1000, "clicks": 10, "orders": 1, "commission": 1.0}
            item[field] = value
            yield item
    yield {1: 1}
    yield {"$tuple": []}
    for container in ([], [1], (), (1,), b"a", set(), frozenset()):
        yield dict(views=container, clicks=container, orders=container, commission=1.0)
    # Seed and workload are fixed, but every answer is recomputed by both sides.
    randomizer = random.Random(912)
    for _ in range(count):
        counters = []
        for _ in range(3):
            if randomizer.randrange(2):
                counters.append(randomizer.randrange(0, 2 ** randomizer.randrange(1, 2000)))
            else:
                counters.append(abs(struct.unpack("d", randomizer.randbytes(8))[0]))
        views, clicks, orders = counters
        if not isinstance(clicks, float) or not math.isnan(clicks):
            if orders > clicks:
                clicks, orders = orders, clicks
        commission = (
            abs(struct.unpack("d", randomizer.randbytes(8))[0])
            if randomizer.randrange(2)
            else randomizer.randrange(2 ** randomizer.randrange(1, 900))
        )
        yield dict(views=views, clicks=clicks, orders=orders, commission=commission)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--count", type=int, default=30000)
    args = parser.parse_args()
    mismatches = 0
    successes = 0
    for index, value in enumerate(cases(args.count), 1):
        before, after = invoke(original, value), invoke(metrics, value)
        successes += before[0] == "ok"
        if before != after:
            mismatches += 1
            print(f"case {index}: {value!r}\n original: {before!r}\n Rust: {after!r}")
    print(f"Compared {index} cases; original succeeded {successes}; mismatches {mismatches}.")
    raise SystemExit(bool(mismatches))


if __name__ == "__main__":
    main()
