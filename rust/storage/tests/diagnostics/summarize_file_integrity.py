"""Surface offline probe measurements in CI annotations without changing tests."""
import json
import sys
from pathlib import Path

for argument in sys.argv[1:]:
    path = Path(argument)
    value = json.loads(path.read_text(encoding='utf-8-sig'))
    name = value['implementation']
    summary = {key:value.get(key) for key in ('implementation','os','python','same_length_rewrites','accepted_changes')}
    level = 'warning' if value['accepted_changes'] else 'notice'
    print(f'::{level} title=File integrity {name} summary::{json.dumps(summary,ensure_ascii=True)}')
    selected = [row for row in value['cases'] if not row['rejected']][:4]
    if not selected:
        selected = value['cases'][:1]
    for row in selected:
        # Generated fixture data only. Capture both signature and independently
        # read content hash; this does not modify or replace contract assertions.
        print(f'::{level} title=File integrity {name} case {row["index"]}::{json.dumps(row,ensure_ascii=True,separators=(",",":"))}')
