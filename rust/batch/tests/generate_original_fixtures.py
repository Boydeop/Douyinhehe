"""Migration-only fixtures computed by the unchanged Python application.

Run from the repository root with its original .venv. No production data/network.
This script is not linked or shipped in the Rust application.
"""
import hashlib
import json
import subprocess
from pathlib import Path
from unittest.mock import patch

from douyinhehe import batch

REFERENCE = '80ede5664f4b3b0d37368019853272dd572626df'
subprocess.run(['git', 'diff', '--exit-code', '--quiet', REFERENCE, '--', 'src/douyinhehe'], check=True)

ROOT = Path('/workspace/scratch/batch-original-fixtures')
BASE = ROOT / 'inputs'
BASE.mkdir(parents=True, exist_ok=True)
SOURCE = BASE / 'video.mp4'
SUBTITLE = ROOT / '字幕.srt'
SOURCE.write_bytes(b'original source fixture\x00video')
SUBTITLE.write_text('1\n00:00:00,000 --> 00:00:01,000\n字幕\n', encoding='utf-8')
BASE_ROW = dict(file='video.mp4', original_url='local://fixture', commercial=True, derivative=True)

rows = []
for name, changes in [
    ('defaults', {}),
    ('zero-and-null', dict(brightness=0, contrast=0, saturation=0, trim_start=0, trim_end=0)),
    ('explicit-null-defaults', dict(brightness=None, contrast=None, saturation=None, trim_start=None, trim_end=None)),
    ('csv-strings', dict(commercial=' Có ', derivative='yes', saturation='0', contrast='1.25', trim_end='')),
    ('bool-number-rejected', dict(saturation=False)),
    ('null-permission-rejected', dict(commercial=None)),
    ('empty-number-default', dict(contrast=' \t ')),
    ('python-blank-controls-default', dict(contrast='\x1c')),
    ('python-numeric-underscores', dict(trim_start='1_000')),
    ('python-unicode-digits', dict(contrast='١.٢٥')),
    ('invalid-number-text', dict(brightness='oops')),
    ('string-coercion', dict(niche=42, cta=True)),

    ('nonblank-c0-number-rejected', dict(contrast='\x1c1\x1c')),
    ('unicode-underscore-exponent', dict(contrast='١_٢.٥e-١')),
    ('underscore-leading-rejected', dict(contrast='_1')),
    ('underscore-double-rejected', dict(contrast='1__0')),
    ('underscore-dot-rejected', dict(contrast='1_.0')),
    ('underscore-exponent-rejected', dict(contrast='1e_0')),
    ('underscore-trailing-rejected', dict(contrast='1_')),
    ('nondecimal-number-rejected', dict(contrast='²')),
    ('nan-rejected', dict(contrast='NaN')),
    ('infinity-rejected', dict(contrast='infinity')),
    ('unicode-blank-default', dict(contrast='\u2003')),
    ('float-overflow-rejected', dict(contrast='1e400')),
    ('int-overflow-rejected', dict(contrast=10**350)),
    ('apostrophe-error-repr', dict(contrast="a'b")),
    ('double-quote-error-repr', dict(contrast='a"b')),
    ('both-quote-error-repr', dict(contrast="a'\"b")),
    ('control-error-repr', dict(contrast="\n'bad'\t")),
    ('private-use-error-repr', dict(contrast='\ue000')),
]:
    value = BASE_ROW | changes
    try:
        answer = {'ok': True, 'payload': batch.parse_manifest_row(value, BASE).payload()}
    except Exception as error:
        answer = {'ok': False, 'kind': type(error).__name__, 'message': str(error)}
    rows.append({'name': name, 'input': value, 'answer': answer})

key_row = BASE_ROW | dict(subtitle='../字幕.srt', brightness=0, contrast=1, saturation=0,
    masks=[{'width': .2, 'x': .1, 'height': .1, 'y': .7, 'mode': 'blur'}])
item = batch.parse_manifest_row(key_row, BASE)
preimages = []
original_sha256 = hashlib.sha256

def spy_sha256(value=b''):
    if value.startswith(b'douyinhehe-v4-render\0'):
        preimages.append(value.decode('utf-8'))
    return original_sha256(value)

with patch.object(batch.hashlib, 'sha256', spy_sha256):
    key = batch.job_key(item)
assert len(preimages) == 1
result = {'reference_commit': REFERENCE,
    'base': str(BASE), 'file': str(SOURCE), 'subtitle': str(BASE / '../字幕.srt'),
    'video_bytes': list(SOURCE.read_bytes()), 'subtitle_text': SUBTITLE.read_text(encoding='utf-8'),
    'rows': rows, 'key_case': {'input': key_row, 'payload': item.payload(), 'preimage': preimages[0], 'key': key}}
Path('rust/batch/tests/fixtures/original-manifest.json').write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
print(f'Computed {len(rows)} normalization cases and the actual original job preimage.')
