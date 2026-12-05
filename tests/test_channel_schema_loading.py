"""Cold schema concurrency remains bounded and obeys task cancellation."""
from concurrent.futures import CancelledError, ThreadPoolExecutor
import threading
from types import SimpleNamespace

import pytest

from douyinhehe.publisher import load_channel_schemas
from douyinhehe.tasks import TaskRecord, task_context, check_cancelled


def test_schema_requests_overlap_in_a_bounded_window_and_keep_channel_order():
    lock=threading.Lock()
    gate=threading.Barrier(4)
    active=peak=0
    calls=[]
    def fetch(identifier, **kwargs):
        nonlocal active,peak
        with lock:
            active+=1
            peak=max(peak,active)
            calls.append(identifier)
        if int(identifier)<4:
            gate.wait(timeout=3)
        with lock:
            active-=1
        if identifier=='6':
            raise ValueError('fixture schema failure')
        return {'properties':{'title':{'type':'string'}}}
    client=SimpleNamespace(integrations=lambda:[{'id':str(i)} for i in range(9)],integration_settings=fetch)
    rows=load_channel_schemas(client)
    assert peak==4 and len(calls)==9
    assert [row['id'] for row in rows]==[str(i) for i in range(9)]
    assert 'schema_error' in rows[6] and 'schema' in rows[0]


def test_schema_cancellation_stops_queued_channels_and_preserves_context():
    task=TaskRecord('schema batch')
    all_started=threading.Event()
    release=threading.Event()
    lock=threading.Lock()
    calls=[]
    def fetch(identifier, **kwargs):
        with lock:
            calls.append(identifier)
            if len(calls)==4:
                all_started.set()
        assert release.wait(3)
        check_cancelled()
        return {}
    client=SimpleNamespace(integrations=lambda:[{'id':str(i)} for i in range(20)],integration_settings=fetch)
    def execute():
        with task_context(task):
            return load_channel_schemas(client)
    with ThreadPoolExecutor(max_workers=1) as pool:
        future=pool.submit(execute)
        assert all_started.wait(3)
        task.cancel_requested.set()
        release.set()
        with pytest.raises(CancelledError):
            future.result(timeout=5)
    assert len(calls)==4
