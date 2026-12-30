"""Private Xorg server and the person's independent keyboard and mouse."""
import json
import os
from pathlib import Path
import pwd
import subprocess as sp
import sys
import tempfile
import time

from evdev import UInput, ecodes as e


def serve(home, user):
    """PID 1 of a disposable namespace. Exiting tears down all its children."""
    sp.run(['ip', 'link', 'set', 'lo', 'up'], check=True)
    mouse = {e.EV_KEY: [e.BTN_LEFT, e.BTN_RIGHT], e.EV_REL: [e.REL_X, e.REL_Y]}
    with (UInput(mouse, name='othersky-test-mouse') as m,
          UInput({e.EV_KEY: list(range(1, 128))}, name='othersky-test-keyboard') as k,
          tempfile.TemporaryDirectory() as tmp):
        os.chown(m.device.path, pwd.getpwnam(user).pw_uid, -1)
        conf = Path(tmp, 'xorg.conf')
        template = Path(__file__).with_suffix('.conf').read_text()
        conf.write_text(template.replace('@mouse@', m.device.path).replace('@keys@', k.device.path))
        server = sp.Popen(['/usr/lib/xorg/Xorg', ':87', '-noreset', '-nolisten', 'tcp',
                           '-auth', home / '.Xauthority', '-config', conf, '-dpi', '96',
                           '-logfile', Path(tmp, 'Xorg.log')])
        try:
            for _ in range(100):
                if Path('/tmp/.X11-unix/X87').exists():
                    break
                time.sleep(.05)
            # Keep a parent to reap Xorg and close its socket before the namespace exits.
            child = os.fork()
            if child:
                while not (home / 'stop').exists() and server.poll() is None:
                    if os.waitpid(child, os.WNOHANG)[0]:
                        break
                    time.sleep(.1)
                return
            account = pwd.getpwnam(user)
            os.initgroups(user, account.pw_gid)
            os.setgid(account.pw_gid)
            os.setuid(account.pw_uid)
            fifo = home / 'person'
            os.mkfifo(fifo)
            script = Path(__file__).with_suffix('.sh')
            env = dict(HOME=str(home), USER=user, PATH='/usr/bin:/bin')
            sp.Popen([script, 'session'], env=env)
            with os.fdopen(os.open(fifo, os.O_RDWR), 'rb', buffering=0) as stream:
                for row in stream:
                    if row.startswith(b'['):
                        sp.Popen([script, 'run', *json.loads(row)], env=env)
                        continue
                    device, kind, code, value = map(int, row.split())
                    dev = m if device == 0 else k
                    dev.write(kind, code, value)
                    dev.syn()
        finally:
            if os.getuid():
                # A failed input process must never try to tear down the privileged server.
                if sys.exc_info()[0]:
                    sys.excepthook(*sys.exc_info())
                os._exit(1)
            server.terminate()
            server.wait(timeout=4)


def send(device, kind, code, value):
    with (home / 'person').open('w') as stream:
        print(device, kind, code, value, file=stream)


def move(x, y, seconds=.06):
    start = root.query_pointer()
    n = max(1, round(seconds / .015))
    for i in range(1, n + 1):
        p = root.query_pointer()
        send(0, e.EV_REL, e.REL_X, round(start.root_x + (x-start.root_x)*i/n) - p.root_x)
        send(0, e.EV_REL, e.REL_Y, round(start.root_y + (y-start.root_y)*i/n) - p.root_y)
        time.sleep(seconds/n)


def key(name, duration=.035):
    aliases = {'CTRL': 'LEFTCTRL', 'ALT': 'LEFTALT', 'SHIFT': 'LEFTSHIFT',
               'SUPER': 'LEFTMETA', 'RETURN': 'ENTER', 'ESCAPE': 'ESC'}
    keys = [getattr(e, 'KEY_' + aliases.get(k, k)) for k in name.upper().split('+')]
    for k in keys:
        send(1, e.EV_KEY, k, 1)
    time.sleep(duration)
    for k in reversed(keys):
        send(1, e.EV_KEY, k, 0)
    time.sleep(.03)


def peer(steps):
    with (home / 'steps').open('w') as stream:
        for step in steps:
            print(json.dumps(step), file=stream)


def seen():
    last = {}
    for path in ['events', 'live']:
        for row in (home / path).read_text().splitlines():
            if row.startswith('{') and row.endswith('}'):
                event = json.loads(row)['event']
                if event in ('motion', 'frame', 'sound'):
                    last[event] = row
                else:
                    print(row)
    for row in last.values():
        print(row)


action, *args = sys.argv[1:]
if action == 'server':
    serve(Path(args[0]), args[1])
    sys.exit()

from Xlib.display import Display
from PIL import ImageGrab

home = Path.home()
root = Display().screen().root
if action == 'launch':
    # Start GUI clients in the same network and PID namespaces as the desktop.
    with (home / 'person').open('w') as fifo:
        print(json.dumps(args), file=fifo)
elif action == 'sleep':
    # The dedicated system bus has no logind. Exercise its signal without suspending the VM.
    import dbus
    bus = dbus.SystemBus()
    if bus.request_name('org.freedesktop.login1') != dbus.bus.REQUEST_NAME_REPLY_PRIMARY_OWNER:
        sys.exit('Expected a private bus without logind')
    for sleeping in (True, False):
        signal = dbus.lowlevel.SignalMessage('/org/freedesktop/login1',
                                             'org.freedesktop.login1.Manager', 'PrepareForSleep')
        signal.append(sleeping, signature='b')
        bus.send_message(signal)
        bus.flush()
        if sleeping:
            time.sleep(2)
elif action == 'takeover':
    at = root.query_pointer()
    move(at.root_x + (12 if at.root_x < 960 else -12), at.root_y)
elif action in ('move', 'click', 'human', 'drag'):
    move(*map(int, args[:2]))
    if action != 'move':
        time.sleep(1)
        button = e.BTN_RIGHT if args[2:] == ['right'] else e.BTN_LEFT
        send(0, e.EV_KEY, button, 1)
        time.sleep(.07)
        try:
            if action == 'drag':
                move(*map(int, args[2:4]), float(args[4]) if len(args) == 5 else .55)
        finally:
            send(0, e.EV_KEY, button, 0)
        time.sleep(.1)
elif action in ('key', 'hold'):
    key(args[0], float(args[1]) if action == 'hold' else .04)
elif action == 'type':
    names = dict(zip(" .,;-/'=[]\\`\n\t",
                     "space dot comma semicolon minus slash apostrophe equal leftbrace rightbrace backslash grave enter tab".split()))
    for shifted, plain in zip('!@#$%^&*()<>:_?"+{}|~', "1234567890.,;-/'=[]\\`"):
        names[shifted] = 'shift+' + names.get(plain, plain)
    for c in args[0]:
        key('shift+' + c if c.isupper() else names.get(c, c))
elif action == 'shot':
    ImageGrab.grab(xdisplay=os.environ['DISPLAY']).save(args[0])
elif action == 'skydive':
    peer(json.loads(Path(args[0]).read_text()))
elif action == 'picture':
    peer([{'picture': str(Path(args[0]).absolute())}])
elif action == 'seen':
    seen()
else:
    sys.exit('Unknown command ' + action)
