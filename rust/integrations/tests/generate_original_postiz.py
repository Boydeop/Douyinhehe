"""Offline publishing characterizations from the unchanged Python application."""
import json
from datetime import datetime, timezone
from pathlib import Path
from tempfile import TemporaryDirectory
import subprocess

import httpx
from douyinhehe.core import Store
from douyinhehe.publisher import PostizClient
from douyinhehe.submissions import PublishRequest, submit_request
from douyinhehe.tasks import TaskRecord, task_context

REFERENCE = '80ede5664f4b3b0d37368019853272dd572626df'
subprocess.run(['git', 'diff', '--exit-code', '--quiet', REFERENCE, '--', 'src/douyinhehe'], check=True)
results = []
for name, ids, body, cancelled in [
    ('mixed-numeric-missing-receipt', ['a', 123], [{'postId':'p','integration':'a'}], False),
    ('boolean-integer-deduplication', ['a', True, 1], [{'postId':'p','integration':'a'}], False),
    ('float-integer-deduplication', ['a', 1.0, 1], [{'postId':'p','integration':'a'}], False),
    ('list-id-unhashable', [['x']], [], False),
    ('dict-id-unhashable', [{'x':'y'}], [], False),
    ('duplicate-string-id', ['a','a'], [{'postId':'p','integration':'a'}], False),
    ('whitespace-id-preserved', [' a '], [{'postId':'p','integration':' a '}], False),
    ('cancel-during-initial-verification', ['a'], [{'postId':'p','integration':'a'}], True),
]:
    with TemporaryDirectory(prefix='douyin-postiz-original-') as folder:
        root = Path(folder)
        video = root/'fixture.mp4'
        video.write_bytes(b'original-publishing-fixture')
        store = Store(root/'state.db')
        configurations = [dict(id=identifier,provider='youtube',settings={'__type':'youtube'}) for identifier in ids]
        request = PublishRequest.capture(video, datetime(2099,1,1,tzinfo=timezone.utc), configurations, 'Nguồn fixture', 'https://fixture.postiz.test')
        calls, payloads = [], []
        def handler(value):
            calls.append(value.url.path)
            if value.url.path.endswith('/upload'):
                return httpx.Response(200,json={'id':'media','path':'uploaded'})
            payloads.append(json.loads(value.content))
            return httpx.Response(200,json=body)
        record = TaskRecord('original fixture')
        if cancelled:
            record.cancel_requested.set()
        with PostizClient('synthetic', 'https://fixture.postiz.test', transport=httpx.MockTransport(handler)) as client:
            try:
                with task_context(record):
                    receipt = submit_request(store, client, request)
                outcome = {'ok':True,'provider_posts':receipt['provider_posts']}
            except Exception as error:
                outcome = {'ok':False,'kind':type(error).__name__,'message':str(error),'posts':getattr(error,'posts',[])}
        row = store.submissions()[0]
        receipt = json.loads(row['receipt_json'])
        results.append({'name':name,'ids':ids,'body':body,'cancelled':cancelled,'request_key':request.key,
            'outcome':outcome,'calls':calls,'post_payloads':payloads,'status':row['status'],
            'receipt_media':receipt.get('media'),'receipt_posts':receipt.get('provider_posts',[])})
Path('rust/integrations/tests/fixtures/original-publishing.json').write_text(json.dumps({'reference':REFERENCE,'cases':results},ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
print(f'Computed {len(results)} original publishing request/status/partial-receipt cases.')
