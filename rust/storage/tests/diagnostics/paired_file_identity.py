"""Compare actual os.stat and public native FileIdentity on the same unchanged file."""
import json
import subprocess
import sys
import tempfile
from pathlib import Path

with tempfile.TemporaryDirectory(prefix='douyin-identity-pair-') as folder:
    path = Path(folder) / 'identity.mp4'
    path.write_bytes(b'fixture')
    before = path.stat()
    command = ['cargo','run','--quiet','--locked','--manifest-path','rust/storage/Cargo.toml',
               '--example','file_integrity_probe','--','--identity',str(path)]
    process = subprocess.run(command, capture_output=True, encoding='utf-8', check=False)
    if process.returncode:
        sys.stderr.write(process.stderr)
        raise SystemExit(process.returncode)
    native = json.loads(process.stdout)
    after = path.stat()
    fields = ('device','inode','size','modified_ns','changed_ns')
    values = lambda stat: (stat.st_dev,stat.st_ino,stat.st_size,stat.st_mtime_ns,stat.st_ctime_ns)
    assert values(before) == values(after), 'Identity fixture changed during observation'
    expected = dict(zip(fields, values(after)))
    differences = {field:dict(original=expected[field],native=native['identity'][field],
                   native_minus_original=native['identity'][field]-expected[field])
                   for field in fields if expected[field] != native['identity'][field]}
    result = dict(original=expected,native=native,differences=differences)
    print(json.dumps(result,ensure_ascii=True,indent=2))
    level = 'warning' if differences else 'notice'
    print(f'::{level} title=Same-file public identity comparison::{json.dumps(result,ensure_ascii=True,separators=(",",":"))}')
