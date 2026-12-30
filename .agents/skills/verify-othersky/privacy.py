"""Print a privacy scene for the X11 desktop at its default text size."""
import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / 'tests/desktops'))
from everyday import command, protected, steps

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('scene', choices=['question', 'personal'])
if parser.parse_args().scene == 'question':
    command('confirm', False, title='Continue?')
    steps.extend([1300, 'question'])
    protected([(640, 84)])
    steps.extend([1500, 'deny'])
else:
    # Instructions, Appearance, Back, Close.
    protected([(572, 220), (737, 312), (520, 93), (756, 93)])
    steps.append('private')

print(json.dumps(steps))
