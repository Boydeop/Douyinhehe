"""Synthetic, offline audit benchmarks; writes only into the selected scratch directory."""

import argparse
import os
import tempfile
from pathlib import Path
import json
import statistics
import subprocess
import sys
import time
import tracemalloc
from PySide6.QtCore import QTimer, QSettings
from PySide6.QtWidgets import QApplication
from PySide6.QtTest import QTest
import httpx
from douyinhehe.processes import run_process
from douyinhehe.workers import Work
from douyinhehe.publisher import PostizClient, clear_schema_cache
from douyinhehe.app import MainWindow
import douyinhehe.editor_workspace as workspace


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-dir", type=Path)
    args = parser.parse_args()
    root = args.output_dir or Path(tempfile.mkdtemp(prefix="douyin-benchmark-"))
    root = root.resolve()
    root.mkdir(parents=True, exist_ok=True)
    os.environ["QT_QPA_PLATFORM"] = "offscreen"
    os.environ["DOUYINHEHE_HOME"] = str(root / "data")
    os.environ["XDG_CONFIG_HOME"] = str(root / "config")
    os.environ["XDG_CACHE_HOME"] = str(root / "cache")

    result = {}
    command = [
        sys.executable,
        "-c",
        "import os; [(os.write(1,b'x'*8192),os.write(2,b'y'*8192)) for _ in range(1024)]",
    ]
    for name, run in [
        ("communicate", lambda: subprocess.run(command, capture_output=True)),
        ("bounded", lambda: run_process(command, timeout=10)),
    ]:
        samples = []
        for _ in range(3):
            tracemalloc.start()
            start = time.perf_counter()
            value = run()
            elapsed = time.perf_counter() - start
            _, peak = tracemalloc.get_traced_memory()
            tracemalloc.stop()
            samples.append(
                {
                    "seconds": round(elapsed, 4),
                    "peak_bytes": peak,
                    "returned_bytes": len(value.stdout) + len(value.stderr),
                }
            )
        result[name] = samples
    QSettings.setDefaultFormat(QSettings.Format.IniFormat)
    QSettings.setPath(QSettings.Format.IniFormat, QSettings.Scope.UserScope, str(root / "settings"))
    app = QApplication([])
    messages = []
    work = Work(lambda report: [report(str(i)) for i in range(10000)])
    work.signals.progress.connect(messages.append)
    start = time.perf_counter()
    work.run()
    app.processEvents()
    result["progress_burst"] = {
        "reports": 10000,
        "signals": len(messages),
        "seconds": round(time.perf_counter() - start, 6),
        "last": messages[-1],
    }
    clear_schema_cache()
    calls = []

    def handler(req):
        time.sleep(0.002)
        calls.append(req.url.path)
        return httpx.Response(
            200, json={"output": {"settings": {"properties": {"title": {"type": "string"}}}}}
        )

    with PostizClient("synthetic-schema-benchmark", transport=httpx.MockTransport(handler)) as client:
        for phase in ("cold", "warm", "force"):
            before = len(calls)
            start = time.perf_counter()
            for i in range(20):
                client.integration_settings(str(i), refresh=phase == "force")
            result["schema_" + phase] = {
                "rpc_count": len(calls) - before,
                "seconds": round(time.perf_counter() - start, 6),
            }
    clear_schema_cache()
    window = MainWindow()
    editor = window.editor_workspace
    editor.sources = [root / f"clip-{i}.mp4" for i in range(500)]
    samples = []
    for _ in range(5):
        start = time.perf_counter()
        snapshot = editor.project_payload()
        samples.append(round(time.perf_counter() - start, 6))
    result["project_snapshot_500"] = {
        "seconds": samples,
        "median": statistics.median(samples),
        "json_bytes": len(json.dumps(snapshot)),
    }
    real_save = workspace.save_project

    def slow_save(path, snapshot):
        time.sleep(0.2)  # controlled slow-disk/fsync latency, not a real disk speed claim
        real_save(path, snapshot)

    workspace.save_project = slow_save
    editor._project_path = root / "project.json"
    ticks = []
    timer = QTimer()
    timer.setInterval(10)
    timer.timeout.connect(lambda: ticks.append(time.perf_counter()))
    timer.start()
    QTest.qWait(40)
    start = time.perf_counter()
    editor.save_project()
    submission_seconds = time.perf_counter() - start
    while window.jobs.workers:
        QTest.qWait(5)
    QTest.qWait(40)
    timer.stop()
    result["slow_project_async"] = {
        "submit_seconds": round(submission_seconds, 6),
        "timer_ticks": len(ticks),
        "max_tick_gap_seconds": round(max(b - a for a, b in zip(ticks, ticks[1:])), 6),
    }
    editor.mark_saved()
    window.close()
    app.processEvents()
    (root / "results.json").write_text(json.dumps(result, indent=2))
    print(json.dumps(result, indent=2))
    print("Results:", root / "results.json")


if __name__ == "__main__":
    main()
