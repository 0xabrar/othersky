#!/usr/bin/env python3
"""proof.py HOME PROOF: keeps what both sides saw, and says whether every command ended as expected."""
import json
from pathlib import Path
import shutil
import sys

home, proof = map(Path, sys.argv[1:])
for name in ('live', 'events', 'desktop.log', '.config/othersky/settings.json'):
    if (home / name).is_file():
        shutil.copy(home / name, proof)

# The last line can still be half written.
rows = [json.loads(row) for row in (home / 'live').read_text().splitlines(keepends=True)
        if row.startswith('{') and row.endswith('}\n')]


def kind(*names):
    return [row for row in rows if row['event'] in names]


checks = kind('result', 'settings')
wrong = [row for row in checks if not row['matched']] + kind('error')
print(f"{len(kind('open'))} sessions, {len(kind('frame'))} pictures, "
      f"{len(checks)} checks, {len(wrong)} wrong")
for row in kind('answer') + wrong:
    print(json.dumps(row))
if wrong:
    sys.exit('NOT PROVEN')
if not checks:
    sys.exit('NOTHING CHECKED')
print('Every command ended as expected. Now look at the pictures.')
