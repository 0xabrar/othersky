"""Drive only the nested desktop created by desktop.sh."""
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import time

from PIL import ImageGrab
from checks import NOTICE, SKY, WORDS, dark, input_state, measure, on, verify, word

scene, binaries, output = sys.argv[1:]
out = Path(output)
home = Path.home()
assert str(home).startswith('/tmp/othersky-home.')
assert int(os.environ['DISPLAY'][1:]) == int(os.environ['OUTER'][1:]) + 10000
assert os.environ['PULSE_SERVER'] == 'unix:' + str(home / 'socket')
bin_dir = Path(binaries)
app_path = bin_dir / 'othersky'
if scene == 'profile':
    app_path = Path(os.environ['PROFILE_TARGET']) / 'release/othersky'
config = home / '.config/othersky/settings.json'
sequence = 0


def shot(label):
    global sequence
    sequence += 1
    im = ImageGrab.grab(xdisplay=os.environ['DISPLAY'])
    im.save(out / f'{sequence:02}-{label}.png', compress_level=1)
    return im


def drive(*args, virtual=False):
    env = os.environ.copy()
    if not virtual:
        env['DISPLAY'] = env['OUTER']
    result = sp.run(['xdotool', *map(str, args)], env=env, stderr=sp.DEVNULL)
    assert result.returncode == 0, 'input failed'


def click(x, y):
    drive('mousemove', x, y, 'sleep', '.07', 'click', 1)


def toggle():
    drive('key', 'ctrl+alt+a')


def start():
    return sp.Popen([app_path], stdout=sp.DEVNULL, stderr=sp.DEVNULL)


def screen():
    return ImageGrab.grab(xdisplay=os.environ['DISPLAY'])


def wait_for(condition, seconds=8):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        assert app.poll() is None, 'app exited'
        im = screen()
        if condition(im):
            return im
        time.sleep(.05)
    shot('timeout')
    raise AssertionError('screen did not reach expected state')


def notice(im):
    return dark(im, SKY[0], NOTICE - 15)


def question(im):
    """Nearly black, where a notice is dark blue. By the sky, or over the button it is about."""
    at = (120, 36) if scene == 'about' else (SKY[0], NOTICE - 15)
    return max(im.getpixel(at)) < 30


def settings(im):
    # The microphone tile is blue in both light and dark themes.
    r, g, b = im.getpixel((640, 250))
    return b > r + 75


def launch():
    global app
    app = start()
    wait_for(lambda im: len(im.crop((465, 14, 495, 43)).getcolors(1000)) > 20, 35)
    shot('off')


def type_request():
    click(*SKY)
    time.sleep(.35)
    shot('entry')
    drive('key', 't', 'e', 's', 't', 'Return')
    time.sleep(.35)
    shot('submitted')


def respond():
    wait_for(question, 12)
    shot('question')
    if scene == 'silence':
        return
    if scene in ('yes', 'no'):
        # A key during typing must not answer, even after the question has settled.
        time.sleep(.95)
        drive('key', 'a', 'Escape' if scene == 'yes' else 'Tab')
        time.sleep(.95)
        assert question(shot('typing'))
        drive('key', 'Escape' if scene == 'yes' else 'Tab', virtual=True)
        time.sleep(.35)
        assert question(shot('synthetic'))
    if scene == 'mouse':
        # Meant for whatever was there a moment ago.
        click(SKY[0], NOTICE)
        # It lights up under the pointer.
        drive('mousemove', 790, 390)
        time.sleep(.35)
        assert question(shot('too-soon'))
        time.sleep(.7)
        click(SKY[0], NOTICE)
    else:
        if scene in ('question', 'about'):
            time.sleep(.95)
        drive('key', 'Tab' if scene in ('yes', 'about') else 'Escape')
    time.sleep(.25)
    shot('answered')
    wait_for(lambda im: not question(im), 3)


def step(label):
    if label == 'off':
        wait_for(lambda im: not on(im), .25)
        shot('off-again')
        drive('mousemove', 790, 390)
    else:
        time.sleep(.32)
        im = shot(label)
    if scene == 'profile':
        if label == 'listening':
            word(im, 'Listening', 74)
        else:
            word(im, 'Fill the field', 105)
        measure(app, label)
        shot(label + '-end')
    elif label in ('goal', 'checklist', 'later', 'connecting'):
        type_request()
    elif label == 'entry':
        click(*SKY)
        time.sleep(.4)
        shot('typing')
    elif label in ('account', 'change'):
        # Starting it again shows the words and buttons, for someone who lost it.
        sp.run([app_path], check=True)
        time.sleep(.55)
        shot('again')
        click(540, WORDS)
        wait_for(settings)
        time.sleep(.2)
        shot('panel')
        click(568, 561 if label == 'account' else 345)
        time.sleep(.45)
        shot('page')
        if label == 'change':
            click(593, 340)
            time.sleep(.25)
            shot('changed')
            wait_for(lambda _: config.exists())
            drive('key', 'Escape')
            time.sleep(.4)
            shot('closed')
    elif label == 'move':
        drive('mousemove', 780, 420)
        time.sleep(.12)
    elif label == 'stop':
        if scene == 'stop-listening':
            drive('keydown', 'ctrl+alt+a')
        else:
            toggle()
    elif label == 'held':
        assert input_state()[0], 'fixture did not hold a key'
        app.kill()
        app.wait()
        time.sleep(.3)
        shot('killed')
        held, cursor = input_state()
        launch()
        assert input_state() == (False, True), 'input state after restart'
        assert cursor, 'missing cursor after kill'
        assert not held, 'key still down immediately after kill'
    server.stdin.write('\n')
    server.stdin.flush()
    if label == 'off' and scene == 'stop-listening':
        # A held shortcut must stay off, even between two repeated key presses.
        until = time.monotonic() + 2
        while time.monotonic() < until:
            assert not on(screen()), 'held shortcut started another session'
            time.sleep(.02)
        drive('keyup', 'ctrl+alt+a')
    if label == 'move':
        time.sleep(.45)
        shot('paused')
        drive('key', 'Escape', 'Escape')
        time.sleep(.25)
        shot('stopped')


def main():
    # Most scenes exercise the global shortcut. Leave one fresh install
    # untouched to cover starting with only the sky.
    if scene != 'listen':
        config.parent.mkdir(parents=True)
        prefs = {'toggleShortcut': 'Ctrl+Alt+A'}
        if scene == 'planner':
            prefs['planner'] = True
        config.write_text(json.dumps(prefs))
    drive('mousemove', 800, 475)
    launch()
    if scene == 'profile':
        measure(app, 'off')
        shot('off-end')
        server.stdin.write("\n")
        server.stdin.flush()
    if scene == 'listen':
        prefs = json.loads(config.read_text())
        assert prefs['toggleShortcut'] == prefs['muteShortcut'] == ''
        click(*SKY)
    else:
        toggle()
    wait_for(notice)
    shot('welcome')
    click(SKY[0], NOTICE)
    drive('mousemove', 820, 470)
    login = home / 'state/othersky/pretend' / base.rsplit(':', 1)[1] / 'auth.json'
    wait_for(lambda im: json.loads(login.read_text()) is not None
             and not on(im) and not dark(im, 640, NOTICE - 15), 15)
    time.sleep(.3)
    shot('ready')
    if scene == 'listen':
        click(*SKY)
        drive('mousemove', 790, 390)
        # The buttons wait a moment for a pointer that comes back.
        time.sleep(.5)
    else:
        toggle()
    if scene in ('yes', 'no', 'mouse', 'about', 'question', 'silence'):
        respond()
    for line in server.stdout:
        if line.startswith('STEP '):
            step(line.split()[1])
        elif not line.startswith(('Start a session', 'Window received')) and 'once in order' not in line:
            print(scene, line.strip(), flush=True)
    time.sleep(.6)
    shot('end')
    assert app.poll() is None, 'app exited'
    assert server.wait() == 0, 'fixture failed'
    if scene in ('used', 'lost', 'expired'):
        time.sleep(2)
        assert notice(shot('persistent')), 'missing reason'
    if scene in ('settings', 'change'):
        wait_for(lambda _: config.exists())
        assert json.loads(config.read_text())['replySize'] == 24
    verify(scene, out)


server = sp.Popen([bin_dir / 'othersky-pretend', scene, '--desktop'],
                  stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.DEVNULL, text=True)
app = None
try:
    base = server.stdout.readline().strip().removeprefix('OTHERSKY_PRETEND=')
    assert re.fullmatch(r'http://127\.0\.0\.1:[0-9]+', base)
    os.environ['OTHERSKY_PRETEND'] = base
    main()
finally:
    for proc in (app, server):
        if proc is not None:
            proc.kill()
            proc.wait()
