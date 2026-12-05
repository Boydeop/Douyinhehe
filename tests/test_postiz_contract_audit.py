"""Contract tests driven by Postiz OpenAPI fixtures, not implementation-shaped mocks."""
from datetime import datetime, timedelta, timezone
import json
from pathlib import Path

import httpx
import pytest

from douyinhehe.core import Store
from douyinhehe.publisher import PostizClient, clear_schema_cache
from douyinhehe.postiz_contracts import ReceiptUncertain
from douyinhehe.submissions import PublishRequest, ReconciliationRequired, submit_request

FIXTURES = Path(__file__).parent / 'fixtures' / 'postiz'


def submit(tmp_path, response, channels=('integration-456',)):
    video = tmp_path / 'video.mp4'
    video.write_bytes(b'video fixture')
    store = Store(tmp_path / 'state.db')
    request = PublishRequest.capture(video, datetime.now(timezone.utc) + timedelta(days=1),
        [{'id': key, 'provider': 'youtube', 'settings': {'__type': 'youtube'}} for key in channels],
        'Nguồn tác giả', 'https://api.postiz.com')
    calls = []
    def handler(req):
        calls.append(req.url.path)
        if req.url.path.endswith('/upload'):
            return httpx.Response(200, json={'id': 'media', 'path': 'https://files.test/media.mp4'})
        return httpx.Response(200, json=response)
    return store, request, calls, httpx.MockTransport(handler)


def test_documented_postId_receipt_is_accepted_and_deduplicated(tmp_path):
    example = json.loads((FIXTURES / 'create-post-200.json').read_text())
    schema = json.loads((FIXTURES / 'create-post-200-schema.json').read_text())
    assert set(schema['items']['properties']) == {'postId', 'integration'}
    store, request, calls, transport = submit(tmp_path, example)
    with PostizClient('synthetic-contract', transport=transport) as client:
        receipt = submit_request(store, client, request)
        assert receipt['provider_ids'] == ['post-123']
        assert receipt['provider_posts'] == [{'post_id': 'post-123', 'integration_id': 'integration-456'}]
        assert submit_request(Store(store.path), client, request) == receipt
    assert len(calls) == 2
    assert store.submissions()[0]['status'] == 'accepted'


@pytest.mark.parametrize('response', [[], None, {'id': 'incorrect-assumption'},
    [{'postId': 'one', 'integration': 'a'}],
    [{'postId': 'one', 'integration': 'a'}, {'postId': 'two', 'integration': 'a'}],
    [{'postId': 'one', 'integration': 'a'}, {'postId': 'two', 'integration': 'unexpected'}],
    [{'postId': 'same', 'integration': 'a'}, {'postId': 'same', 'integration': 'b'}],
    [{'postId': '', 'integration': 'a'}, {'postId': 'two', 'integration': 'b'}]])
def test_incomplete_or_invalid_200_receipt_stays_unknown_and_cannot_resend(tmp_path, response):
    store, request, calls, transport = submit(tmp_path, response, ('a', 'b'))
    with PostizClient('synthetic-contract', transport=transport) as client:
        with pytest.raises(ReceiptUncertain):
            submit_request(store, client, request)
        row = store.submissions()[0]
        assert row['status'] == 'unknown'
        receipt = json.loads(row['receipt_json'])
        assert receipt['media']['id'] == 'media'
        if isinstance(response, list) and response and response[0].get('postId') == 'one':
            assert receipt['provider_posts'][0] == {'post_id': 'one', 'integration_id': 'a'}
        with pytest.raises(ReconciliationRequired):
            submit_request(Store(store.path), client, request)
    assert len(calls) == 2


def test_multichannel_receipt_maps_by_integration_not_response_order(tmp_path):
    store, request, calls, transport = submit(tmp_path,
        [{'postId': 'post-b', 'integration': 'b'}, {'postId': 'post-a', 'integration': 'a'}], ('a', 'b'))
    with PostizClient('synthetic-contract', transport=transport) as client:
        receipt = submit_request(store, client, request)
    assert {r['integration_id']: r['post_id'] for r in receipt['provider_posts']} == {'a': 'post-a', 'b': 'post-b'}
    assert store.submissions()[0]['status'] == 'accepted'


def test_schema_cache_isolated_by_server_account_channel_and_refresh(monkeypatch):
    import douyinhehe.publisher as publisher
    clear_schema_cache()
    calls = []
    def handler(req):
        calls.append((req.url.host, req.headers['authorization'], req.url.path))
        return httpx.Response(200, json={'output': {'settings': {'properties': {'title': {'type': 'string'}}}}})
    def load(secret, base, channel, **kwargs):
        with PostizClient(secret, base, transport=httpx.MockTransport(handler)) as client:
            return client.integration_settings(channel, **kwargs)
    try:
        first = load('one', 'https://api.postiz.com', 'a')
        first['properties'].clear()
        assert load('one', 'https://api.postiz.com', 'a')['properties']
        assert len(calls) == 1
        load('two', 'https://api.postiz.com', 'a')
        load('one', 'https://selfhost.test', 'a')
        load('one', 'https://api.postiz.com', 'b')
        load('one', 'https://api.postiz.com', 'a', refresh=True)
        assert len(calls) == 5
        monkeypatch.setattr(publisher, 'SCHEMA_TTL_SECONDS', -1)
        load('one', 'https://api.postiz.com', 'a')
        assert len(calls) == 6
    finally:
        clear_schema_cache()
