"""Compute receipt persistence expectations using the unchanged submission function."""
import json
import subprocess
import sys
from pathlib import Path

REFERENCE = '80ede5664f4b3b0d37368019853272dd572626df'
subprocess.run(['git','diff','--exit-code','--quiet',REFERENCE,'--','src/douyinhehe'],check=True)
sys.path.insert(0, str(Path('rust/reference').resolve()))
from integrations_oracle import contract

inputs = [
    dict(op='submission', expected=['a'], body=[dict(postId='remote-p', integration='a')], fail_accepted=True),
    dict(op='submission', expected=['a','b'], body=[dict(postId='remote-p', integration='a'),dict(postId='remote-q',integration='b')], fail_accepted=True),
    dict(op='submission', expected=['a'], body=[dict(postId='remote-p', integration='a')], fail_accepted=True, lose_owner=True),
    dict(op='submission', expected=['a','b'], body=[dict(postId='remote-p', integration='a')], lose_owner=True),
]
results = [dict(input=value, expected=contract(value)) for value in inputs]
Path('rust/integrations/tests/fixtures/original-receipt-persistence.json').write_text(json.dumps(dict(reference=REFERENCE,cases=results),ensure_ascii=False,indent=2)+'\n')
print(f'Computed {len(results)} original persistence/owner-fence cases.')
