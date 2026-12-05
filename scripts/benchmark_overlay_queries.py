"""Offline synthetic benchmarks for schema concurrency, font reuse and background pages."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import tempfile
import threading
import time
import tracemalloc

import httpx
from PySide6.QtCore import QSettings, QTimer
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication

from douyinhehe.app import MainWindow
from douyinhehe.core import Store
from douyinhehe.overlay_layout import layout_cta, cached_font
from douyinhehe.publisher import PostizClient, clear_schema_cache, load_channel_schemas


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-dir", type=Path)
    args = parser.parse_args()
    root = (args.output_dir or Path(tempfile.mkdtemp(prefix="douyin-overlay-bench-"))).resolve()
    root.mkdir(parents=True, exist_ok=True)
    os.environ["QT_QPA_PLATFORM"] = "offscreen"
    os.environ["DOUYINHEHE_HOME"] = str(root / "data")
    os.environ["XDG_CONFIG_HOME"] = str(root / "config")
    os.environ["XDG_CACHE_HOME"] = str(root / "cache")
    QSettings.setDefaultFormat(QSettings.Format.IniFormat)
    QSettings.setPath(QSettings.Format.IniFormat, QSettings.Scope.UserScope, str(root / "settings"))
    results = {}
    for concurrency in (1, 4):
        samples = []
        for _ in range(3):
            clear_schema_cache()
            lock = threading.Lock()
            active = peak = calls = 0

            def handler(request):
                nonlocal active, peak, calls
                if request.url.path.endswith("/integrations"):
                    return httpx.Response(200, json=[{"id": str(i)} for i in range(20)])
                with lock:
                    active += 1
                    peak = max(peak, active)
                    calls += 1
                time.sleep(0.01)  # controlled mock network latency
                with lock:
                    active -= 1
                return httpx.Response(200, json={"output": {"settings": {"properties": {}}}})

            with PostizClient("synthetic-benchmark", transport=httpx.MockTransport(handler)) as client:
                start = time.perf_counter()
                load_channel_schemas(client, concurrency=concurrency)
                samples.append(
                    {"seconds": round(time.perf_counter() - start, 6), "calls": calls, "peak": peak}
                )
        results[f"schemas_{concurrency}"] = samples
    clear_schema_cache()
    store = Store(root / "products.db")
    with store._connect() as connection:
        connection.execute("DELETE FROM products")
        connection.executemany(
            "INSERT INTO products(name,niche,affiliate_url,campaign,created_at) VALUES(?,?,?,?,?)",
            [
                (
                    f"Product {i} " + "description " * 10,
                    "niche",
                    "https://shop.test/" + "x" * 100,
                    "campaign",
                    "2026",
                )
                for i in range(10000)
            ],
        )
    for mode in ("all", "page"):
        tracemalloc.start()
        start = time.perf_counter()
        if mode == "all":
            with store._connect() as connection:
                rows = [dict(row) for row in connection.execute("SELECT * FROM products ORDER BY id DESC")]
            payload = "\n".join(str(row) for row in rows)
            count = len(rows)
        else:
            rows = store.products(51)
            count = len(rows)
            payload = None
        seconds = time.perf_counter() - start
        _, peak = tracemalloc.get_traced_memory()
        tracemalloc.stop()
        results[f"products_{mode}"] = {"seconds": round(seconds, 6), "peak_bytes": peak, "rows": count}
        del rows, payload
    text = "MUA NGAY SẢN PHẨM ƯU ĐÃI HÔM NAY, XEM MÔ TẢ TRONG TRANG KÊNH TRƯỚC KHI ĐẶT HÀNG. " * 1
    for mode in ("cold", "reuse_fonts", "reuse_layout"):
        cached_font.cache_clear()
        layout_cta.cache_clear()
        start = time.perf_counter()
        misses = 0
        for _ in range(50):
            if mode == "cold":
                cached_font.cache_clear()
            if mode != "reuse_layout":
                layout_cta.cache_clear()
            before = cached_font.cache_info().misses
            layout_cta(text, 720, 1280, 90)
            misses += cached_font.cache_info().misses - before
        results[f"layout_{mode}"] = {"seconds": round(time.perf_counter() - start, 6), "font_loads": misses}
    app = QApplication([])
    window = MainWindow()

    def slow_query(*args, **kwargs):
        time.sleep(0.15)
        return [{"id": str(i), "receipt_json": "{}", "request_json": "{}"} for i in range(51)]

    window.store.submissions = slow_query
    ticks = []
    timer = QTimer()
    timer.setInterval(10)
    timer.timeout.connect(lambda: ticks.append(time.perf_counter()))
    for mode in ("sync", "async"):
        ticks.clear()
        timer.start()
        QTest.qWait(50)
        start = time.perf_counter()
        if mode == "sync":
            slow_query()
        else:
            window.publish_controller.refresh_receipts(reset=True)
        submitted = time.perf_counter() - start
        while window.jobs.workers:
            QTest.qWait(5)
        QTest.qWait(50)
        timer.stop()
        results[f"receipts_{mode}"] = {
            "submit_seconds": round(submitted, 6),
            "max_tick_gap_seconds": round(max(b - a for a, b in zip(ticks, ticks[1:])), 6),
            "ticks": len(ticks),
        }
    window.editor_workspace.mark_saved()
    window.close()
    app.processEvents()
    target = root / "results.json"
    target.write_text(json.dumps(results, indent=2))
    print(json.dumps(results, indent=2))
    print("Results:", target)


if __name__ == "__main__":
    main()
