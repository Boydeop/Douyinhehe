"""Offline synthetic discovery/source/count workloads for the b6669c4 follow-up audit."""

from __future__ import annotations
import argparse
import json
from pathlib import Path
import tempfile
import time
import tracemalloc
from douyinhehe.core import Store
from f2_worker import write_results


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-dir", type=Path)
    args = parser.parse_args()
    root = (args.output_dir or Path(tempfile.mkdtemp(prefix="douyin-history-bench-"))).resolve()
    root.mkdir(parents=True, exist_ok=True)
    history = root / "downloads"
    history.mkdir(exist_ok=True)
    for i in range(10000):
        folder = history / f"creator-{i // 100}"
        folder.mkdir(exist_ok=True)
        (folder / f"old-{i}.mp4").touch()
    session = history / "F2-current"
    session.mkdir(exist_ok=True)
    (session / "new.mp4").write_bytes(b"x" * 2048)
    output = {}
    for mode in ("history", "session-results"):
        samples = []
        for _ in range(3):
            start = time.perf_counter()
            if mode == "history":
                counts = []
                for _ in range(2):
                    snapshot = {
                        path.resolve(): (path.stat().st_size, path.stat().st_mtime_ns)
                        for path in history.rglob("*.mp4")
                        if path.is_file()
                    }
                    counts.append(len(snapshot))
                sample = {"examined_files": sum(counts)}
            else:
                result = root / "f2-result.json"
                write_results(session, result)
                rows = json.loads(result.read_text(encoding="utf-8"))["files"]
                sample = {"examined_files": len(rows)}
            sample["seconds"] = round(time.perf_counter() - start, 6)
            samples.append(sample)
        output[mode] = samples
    store = Store(root / "sources.db")
    with store._connect() as conn:
        conn.execute("DELETE FROM sources")
        conn.execute("DELETE FROM render_jobs")
        conn.executemany(
            "INSERT INTO sources(url,creator,evidence,commercial,derivative,platforms,created_at) VALUES(?,?,?,?,?,?,?)",
            [(f"local://source-{i}", "", "", 1, 1, "youtube", "2026") for i in range(10000)],
        )
        conn.executemany(
            "INSERT INTO render_jobs(job_key,status,payload,created_at,updated_at) VALUES(?,?,?,?,?)",
            [(f"job-{i}", "done" if i < 9500 else "pending", "{}", "2026", "2026") for i in range(10000)],
        )
    for mode in ("all", "page"):
        tracemalloc.start()
        start = time.perf_counter()
        rows = store.sources(limit=None if mode == "all" else 51)
        payload = (
            "\n".join(f"#{row['id']} · {row['niche']} · {row['url']}" for row in rows)
            if mode == "all"
            else None
        )
        _, peak = tracemalloc.get_traced_memory()
        output["sources_" + mode] = {
            "seconds": round(time.perf_counter() - start, 6),
            "peak_bytes": peak,
            "rows": len(rows),
        }
        del rows, payload
        tracemalloc.stop()
    for queries in (100, 1):
        start = time.perf_counter()
        for _ in range(queries):
            store.render_counts()
        output[f"counts_{queries}_queries"] = {"seconds": round(time.perf_counter() - start, 6)}
    start = time.perf_counter()
    for _ in range(100):
        store.pending_render_count()
    output["pending_100_queries"] = {"seconds": round(time.perf_counter() - start, 6)}
    target = root / "results.json"
    target.write_text(json.dumps(output, indent=2))
    print(json.dumps(output, indent=2))
    print("Results:", target)


if __name__ == "__main__":
    main()
