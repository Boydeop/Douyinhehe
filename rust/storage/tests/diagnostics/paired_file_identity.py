"""Assert actual os.stat and public native FileIdentity on the same unchanged paths."""
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

fields = ('device','inode','size','modified_ns','changed_ns')
values = lambda stat: (stat.st_dev,stat.st_ino,stat.st_size,stat.st_mtime_ns,stat.st_ctime_ns)
with tempfile.TemporaryDirectory(prefix='douyin-identity-pair-') as folder:
    root = Path(folder)
    normal = root/'identity.mp4'
    normal.write_bytes(b'fixture')
    ancient = root/'pre-epoch.mp4'
    ancient.write_bytes(b'fixture')
    os.utime(ancient, ns=(-1_000_000_100,-1_000_000_100))
    assert ancient.stat().st_mtime_ns < 0, 'Pre-epoch fixture was not created'
    directory = root/'directory'
    directory.mkdir()
    results = []
    for name, path in [('regular',normal),('pre-epoch',ancient),('directory',directory)]:
        before = path.stat()
        command = ['cargo','run','--quiet','--locked','--manifest-path','rust/storage/Cargo.toml',
                   '--example','file_integrity_probe','--','--identity',str(path)]
        process = subprocess.run(command, capture_output=True, encoding='utf-8', check=False)
        if process.returncode:
            sys.stderr.write(process.stderr)
            raise SystemExit(process.returncode)
        native = json.loads(process.stdout)
        after = path.stat()
        assert values(before) == values(after), 'Identity fixture changed during observation'
        expected = dict(zip(fields, values(after)))
        differences = {field:dict(original=expected[field],native=native['identity'][field],
                       native_minus_original=native['identity'][field]-expected[field])
                       for field in fields if expected[field] != native['identity'][field]}
        result = dict(case=name,original=expected,native=native,differences=differences)
        results.append(result)
        print(json.dumps(result,ensure_ascii=True,indent=2))
        level = 'error' if differences else 'notice'
        print(f'::{level} title=Same-file public identity {name}::{json.dumps(result,ensure_ascii=True,separators=(",",":"))}')
    assert all(not result['differences'] for result in results), 'Public FileIdentity differs from unchanged Python os.stat'
