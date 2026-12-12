"""Execute unchanged Python AssetRef/file_sha256 on no-delay same-length rewrites."""
import hashlib
import json
import platform
import subprocess
import tempfile
from pathlib import Path

REFERENCE = '80ede5664f4b3b0d37368019853272dd572626df'
SOURCES = ['src/douyinhehe/assets.py', 'src/douyinhehe/file_ops.py', 'src/douyinhehe/tasks.py']
subprocess.run(['git', 'diff', '--exit-code', '--quiet', REFERENCE, '--', *SOURCES], check=True)
from douyinhehe.assets import AssetRef
from douyinhehe.file_ops import _HASH_CACHE

cases = []
with tempfile.TemporaryDirectory(prefix='douyin-original-integrity-') as folder:
    for index in range(256):
        path = Path(folder) / f'same-length-{index}.mp4'
        path.write_bytes(b'original')
        asset = AssetRef.inspect(path)
        # No delay, flush workaround, stat query or length change before verify.
        path.write_bytes(b'changed!')
        try:
            asset.verify()
            rejected, error = False, None
        except Exception as exc:
            rejected, error = True, f'{type(exc).__name__}: {exc}'
        stat = path.stat()
        actual = hashlib.sha256(path.read_bytes()).hexdigest()
        signatures = [key[1:] for key in _HASH_CACHE if key[0] == str(path.resolve())]
        cases.append(dict(index=index, captured_sha256=asset.sha256, actual_sha256=actual,
            rejected=rejected, error=error, after=dict(device=stat.st_dev,inode=stat.st_ino,
            size=stat.st_size,modified_ns=stat.st_mtime_ns,changed_ns=stat.st_ctime_ns),
            cached_signatures=signatures))
print(json.dumps(dict(implementation='unchanged-original',os=platform.system(),python=platform.python_version(),
    source_sha256={name:hashlib.sha256(Path(name).read_bytes()).hexdigest() for name in SOURCES},
    same_length_rewrites=len(cases),accepted_changes=sum(not row['rejected'] for row in cases),cases=cases),ensure_ascii=False,indent=2))
