"""Cancellation must reach one boundary without extra API calls or surviving pipe owners."""
from concurrent.futures import CancelledError, ThreadPoolExecutor
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import threading
import time
import tracemalloc
from types import ModuleType, SimpleNamespace

import pytest

from douyinhehe.core import Store
from douyinhehe.processes import run_process
from douyinhehe.subtitles import Caption, translate_srt, write_srt
from douyinhehe.tasks import TaskRecord, task_context


@pytest.mark.parametrize('review,cancel_at', [(False, 1), (True, 1), (True, 2)])
def test_cancel_translation_stops_next_batch_and_review(tmp_path, monkeypatch, review, cancel_at):
    source = tmp_path / 'source.srt'
    target = tmp_path / 'result.srt'
    write_srt([Caption('00:00:00,000 --> 00:00:01,000', f'句子 {i}') for i in range(33)], source)
    target.write_text('prior subtitle', encoding='utf-8')
    task = TaskRecord('translate')
    calls, closed = [], []
    def generate(**kwargs):
        calls.append(kwargs)
        if len(calls) == cancel_at:
            task.cancel_requested.set()
        return SimpleNamespace(text=json.dumps(['Bản dịch'] * 16))
    google = ModuleType('google')
    google.genai = SimpleNamespace(Client=lambda **kwargs: SimpleNamespace(
        models=SimpleNamespace(generate_content=generate), close=lambda: closed.append(True)))
    monkeypatch.setitem(sys.modules, 'google', google)
    with task_context(task), pytest.raises(CancelledError):
        translate_srt(source, target, Store(tmp_path / 'state.db'), api_key='fixture',
                      model_name='synthetic', confirmed_free_tier=True, review=review)
    assert len(calls) == cancel_at
    assert closed == [True]
    assert target.read_text(encoding='utf-8') == 'prior subtitle'


def test_incremental_process_output_and_input_are_not_replayed():
    events = []
    result = run_process([sys.executable, '-u', '-c',
        "import sys,time; s=sys.stdin.read(); print(s,flush=True); time.sleep(.25); print('end',flush=True)"],
        input='hello', text=True, timeout=5, on_output=events.append)
    assert result.returncode == 0
    assert result.stdout.replace('\r\n','\n') == 'hello\nend\n'
    assert ''.join(events).replace('\r\n','\n') == 'hello\nend\n'


def test_noisy_process_has_bounded_memory_and_diagnostic_tails():
    limit = 65536
    tracemalloc.start()
    try:
        result = run_process([sys.executable, '-c',
            "import os; [(os.write(1,b'x'*8192),os.write(2,b'y'*8192)) for _ in range(1024)]"],
            timeout=10, output_limit=limit)
        _, peak = tracemalloc.get_traced_memory()
    finally:
        tracemalloc.stop()
    assert result.returncode == 0
    assert result.stdout == b'x' * limit and result.stderr == b'y' * limit
    assert peak < 2 * 1024 * 1024


@pytest.mark.skipif(os.name == 'nt', reason='Unix SIGTERM/SIGKILL process group regression')
@pytest.mark.parametrize('mode', ['cancel', 'timeout', 'leader-exits'])
def test_stubborn_descendant_cannot_hold_pipe_cleanup_open(tmp_path, mode):
    ready = tmp_path / 'child.pid'
    child_code = ("import os,signal,time; from pathlib import Path; "
                  "signal.signal(signal.SIGTERM,signal.SIG_IGN); "
                  f"Path({str(ready)!r}).write_text(str(os.getpid())); time.sleep(30)")
    parent_code = (f"import subprocess,sys,time; from pathlib import Path; "
                   f"subprocess.Popen([sys.executable,'-c',{child_code!r}]); "
                   + (f"\nwhile not Path({str(ready)!r}).exists(): time.sleep(.01)\n" if mode == 'leader-exits' else '')
                   + ("time.sleep(30)" if mode != 'leader-exits' else ''))
    task = TaskRecord('stubborn process')
    def execute():
        with task_context(task):
            return run_process([sys.executable, '-c', parent_code], timeout=1.5 if mode == 'timeout' else 10)
    start = time.monotonic()
    child_pid = None
    try:
        with ThreadPoolExecutor(max_workers=1) as pool:
            future = pool.submit(execute)
            while not ready.exists() and time.monotonic() - start < 3:
                time.sleep(.01)
            assert ready.exists()
            child_pid = int(ready.read_text())
            if mode == 'cancel':
                task.cancel_requested.set()
                with pytest.raises(CancelledError):
                    future.result(timeout=5)
            elif mode == 'timeout':
                with pytest.raises(subprocess.TimeoutExpired):
                    future.result(timeout=5)
            else:
                assert future.result(timeout=5).returncode == 0
        assert time.monotonic() - start < 5
        def live():
            try:
                state = Path(f'/proc/{child_pid}/stat').read_text().split()[2]
                return state != 'Z'
            except FileNotFoundError:
                return False
        deadline = time.monotonic() + 1
        while live() and time.monotonic() < deadline:
            time.sleep(.02)
        assert not live()
    finally:
        task.cancel_requested.set()
        if child_pid:
            try:
                os.kill(child_pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
