"""Drive only the private Shell started by gnome.sh, via Mutter's own test devices."""

import json
import os
from pathlib import Path
import re
import shutil
import signal
import socket
import subprocess as sp
import sys
import tempfile
import threading
import time
import traceback

here = Path(__file__).resolve().parent
script = here / 'gnome.sh'
home = Path.home()
state = home / '.cache/othersky-gnome-test'


def start(scale='1'):
    if scale not in ('1', '1.5', '2', '90', 'two'):
        sys.exit('start [1|1.5|2|90|two]')
    state.mkdir(mode=0o700, parents=True)
    folder = Path(tempfile.mkdtemp(dir='/tmp', prefix='task.'))
    (state / 'home').write_text(str(folder))
    (folder / 'run').mkdir(mode=0o700)
    env = dict(
        HOME=str(folder),
        USER=os.environ['USER'],
        LANG='C.UTF-8',
        PATH=f"{here.parent}/app:/usr/bin:/bin",
        XDG_RUNTIME_DIR=str(folder / 'run'),
        XDG_CURRENT_DESKTOP='GNOME',
        XDG_SESSION_TYPE='wayland',
        GDK_BACKEND='wayland',
        LIBGL_ALWAYS_SOFTWARE='1',
        LP_NUM_THREADS='3',
        PULSE_SERVER='unix:' + str(folder / 'run/pulse/native'),
    )
    sp.run(['./install.py', 'target/debug/othersky'], env=env, check=True)
    with (folder / 'log').open('w') as log:
        proc = sp.Popen(
            ['dbus-run-session', '--', script, '_session', scale],
            stdin=sp.DEVNULL,
            stdout=log,
            stderr=log,
            env=env,
            start_new_session=True,
        )
    for _ in range(450):
        if (folder / 'control').exists():
            print(folder)
            return
        if proc.poll() is not None:
            break
        time.sleep(0.1)
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    sys.exit(f"Startup failed. Check {folder}/log then run stop.")


def client(command, *args):
    if command == 'start':
        return start(*args)
    folder = Path((state / 'home').read_text())
    assert (
        re.fullmatch(r'/tmp/task\.[a-zA-Z0-9_]{8}', str(folder)) and folder.owner() == home.owner()
    )
    if command == 'seen':
        for name in ('events', 'peer'):
            print((folder / name).read_text(), end='')
        return
    if command in ('shot', 'skydive', 'picture'):
        path = Path(os.environ['CALL_DIR']) / args[0]
        args = [json.loads(path.read_text())] if command == 'skydive' else [str(path), *args[1:]]
    if command != 'stop' or (folder / 'control').exists():
        with socket.socket(socket.AF_UNIX) as s:
            try:
                s.connect(str(folder / 'control'))
            except ConnectionRefusedError:
                if command != 'stop':
                    raise
            else:
                s.sendall((json.dumps([command, *args]) + '\n').encode())
                reply = s.makefile().read().strip()
                if reply != 'ok':
                    sys.exit(reply or 'Session ended unexpectedly')
    if command == 'stop':
        time.sleep(1)
        if (
            (folder / 'reserved').exists()
            and Path('/tmp/.X0-lock').exists()
            and (folder / 'reserved').samefile('/tmp/.X0-lock')
        ):
            Path('/tmp/.X0-lock').unlink()
        (state / 'home').unlink()
        state.rmdir()
        shutil.rmtree(folder)


if sys.argv[1] != '_session':
    client(*sys.argv[1:])
    sys.exit()

if (
    home != Path(os.environ['XDG_RUNTIME_DIR']).parent
    or os.getpgrp() != os.getsid(0)
    or os.getppid() != os.getpgrp()
):
    sys.exit('Use gnome.sh start')

import dbus
import dbus.mainloop.glib
from evdev import UInput, ecodes
from capture import Camera, Gst, GLib

shell_pid, mode = sys.argv[2:]
dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
threading.Thread(target=GLib.MainLoop().run, daemon=True).start()
Gst.init(None)


def interface(name, path, kind=None):
    return dbus.Interface(bus.get_object(name, path), kind or name)


def mutter(name, path=None, suffix=''):
    service = 'org.gnome.Mutter.' + name
    return interface(service, path or '/' + service.replace('.', '/'), service + suffix)


def start_stream(cast, path, output):
    ids = []
    mutter('ScreenCast', path, '.Stream').connect_to_signal(
        'PipeWireStreamAdded', lambda i: ids.append(int(i))
    )
    cast.Start()
    for _ in range(80):
        if ids:
            break
        time.sleep(0.05)
    pipe = Gst.parse_launch(f'pipewiresrc path={ids[0]} always-copy=true ! ' + output)
    pipe.set_state(Gst.State.PLAYING)
    return pipe


class Monitor(Camera):
    def __init__(self, name):
        self.remote = mutter('RemoteDesktop', mutter('RemoteDesktop').CreateSession(), '.Session')
        props = interface(
            'org.gnome.Mutter.RemoteDesktop',
            self.remote.object_path,
            'org.freedesktop.DBus.Properties',
        )
        ident = props.Get('org.gnome.Mutter.RemoteDesktop.Session', 'SessionId')
        cast = mutter(
            'ScreenCast',
            mutter('ScreenCast').CreateSession({'remote-desktop-session-id': ident}),
            '.Session',
        )
        self.stream = cast.RecordMonitor(name, {'cursor-mode': dbus.UInt32(1)})
        self.pipeline = start_stream(
            self.remote,
            self.stream,
            'videoconvert ! video/x-raw,format=RGB ! appsink name=frames sync=false max-buffers=1 drop=true',
        )
        self.sink = self.pipeline.get_by_name('frames')
        self.latest = None

    def stop(self):
        self.pipeline.set_state(Gst.State.NULL)
        self.remote.Stop()


config = mutter('DisplayConfig')
scale = float(mode) if mode in ('1.5', '2') else 1.0
screens = []


def configure():
    serial, monitors, logical, _ = config.GetCurrentState()
    layout = [
        (i * 1280, 0, scale, int(mode == '90'), i == 0, [(m[0][0], m[1][0][0], {})])
        for i, m in enumerate(monitors)
    ]
    config.ApplyMonitorsConfig(serial, 1, layout, {'layout-mode': dbus.UInt32(1)})
    time.sleep(0.7)
    for m in monitors[len(screens) :]:
        screens.append(Monitor(m[0][0]))


def plug():
    global virtual, sink
    assert len(screens) == 1 and scale == 1 and mode != '90'
    virtual = mutter(
        'ScreenCast',
        mutter('ScreenCast').CreateSession(dbus.Dictionary({}, signature='sv')),
        '.Session',
    )
    path = virtual.RecordVirtual({'is-platform': dbus.Boolean(True)})
    sink = start_stream(virtual, path, 'video/x-raw,width=1024,height=768 ! fakesink sync=false')
    time.sleep(1)
    configure()
    assert len(screens) == 2


def unplug():
    assert len(screens) == 2
    screens.pop().stop()
    virtual.Stop()
    sink.set_state(Gst.State.NULL)


def move(x, y):
    screen = screens[int(x >= 1280)]
    screen.remote.NotifyPointerMotionAbsolute(
        screen.stream, float(x % 1280) * scale, float(y) * scale
    )


def mouse(action, *coords):
    x, y, *end = map(int, coords)
    move(x, y)
    time.sleep(1.05)
    if action == 'move':
        return
    remote = screens[0].remote
    button = 273 if action == 'right' else 272
    # Headless Mutter uses its remote device. The debug build independently
    # checks the same physical press through the fixture's evdev mouse.
    if action == 'human':
        physical.write(ecodes.EV_KEY, ecodes.BTN_LEFT, 1)
        physical.syn()
    remote.NotifyPointerButton(button, True)
    try:
        time.sleep(0.08)
        if action == 'drag':
            a, b, *duration = end
            steps = max(1, (duration or [600])[0] // 20)
            for i in range(1, steps + 1):
                move(x + (a - x) * i / steps, y + (b - y) * i / steps)
                time.sleep(0.02)
    finally:
        remote.NotifyPointerButton(button, False)
        if action == 'human':
            physical.write(ecodes.EV_KEY, ecodes.BTN_LEFT, 0)
            physical.syn()
    time.sleep(0.35)


def key(name, duration=0.06):
    aliases = {
        'CTRL': 'LEFTCTRL',
        'SHIFT': 'LEFTSHIFT',
        'SUPER': 'LEFTMETA',
        'ALT': 'LEFTALT',
        'RETURN': 'ENTER',
        'ESCAPE': 'ESC',
        ' ': 'SPACE',
        '.': 'DOT',
        ',': 'COMMA',
        '-': 'MINUS',
        '/': 'SLASH',
        '\n': 'ENTER',
    }
    keys = [ecodes.ecodes['KEY_' + aliases.get(k, k)] for k in name.upper().split('+')]
    send = screens[0].remote.NotifyKeyboardKeycode
    for code in keys:
        send(code, True)
    try:
        time.sleep(float(duration))
    finally:
        for code in reversed(keys):
            send(code, False)


def run(*args, **kwargs):
    process = sp.Popen(args, **kwargs)
    threading.Thread(target=process.wait, daemon=True).start()
    return process


def launch(*args):
    global app
    app = run(home / '.local/bin/othersky', '--log', *args, env=app_env)


def command(action, *args):
    if action in ('human', 'click', 'move', 'drag', 'right'):
        mouse(action, *args)
    elif action == 'takeover':
        physical.write(ecodes.EV_REL, ecodes.REL_X, 12)
        physical.syn()
        screens[0].remote.NotifyPointerMotionRelative(12.0, 0.0)
    elif action in ('key', 'hold'):
        key(*args)
    elif action == 'type':
        for char in args[0]:
            key(('shift+' if char.isupper() else '') + char, 0.025)
    elif action == 'shot':
        time.sleep(0.25)
        screens[int(args[1]) if len(args) > 1 else 0].frame().save(args[0])
    elif action in ('picture', 'skydive'):
        steps = [{'picture': args[0]}] if action == 'picture' else args[0]
        for step in steps:
            print(json.dumps(step), file=peer.stdin, flush=True)
    elif action == 'app':
        run(*args)
    elif action == 'launch':
        launch(*args)
    elif action == 'lock':
        key('super+l')
    elif action == 'unlock':
        manager.UnlockSession('c1')
    elif action == 'idle':
        interface(
            'org.gnome.SessionManager',
            '/org/gnome/SessionManager/Presence',
            'org.gnome.SessionManager.Presence',
        ).SetStatus(3)
    elif action == 'sleep':
        manager.Sleep(args[0] == 'on')
    elif action == 'plug':
        plug()
    elif action == 'unplug':
        unplug()
    elif action != 'stop':
        raise ValueError(action)


configure()
if mode == 'two':
    plug()
manager = interface(
    'org.freedesktop.login1', '/org/freedesktop/login1', 'org.freedesktop.login1.Manager'
)
(auth,) = (home / 'run').glob('.mutter-Xwaylandauth.*')
display = min(
    int(p.name[2:-5]) for p in Path('/tmp').glob('.X*-lock') if p.read_text().strip() == shell_pid
)
app_env = dict(os.environ, DISPLAY=':' + str(display), XAUTHORITY=str(auth))
run('/usr/libexec/gsd-media-keys', env=app_env)
if scale == 2:
    run('/usr/libexec/gsd-xsettings', env=app_env)
key('esc')
time.sleep(0.6)
run('python3', '-B', here / 'window.py', 'org.othersky.Probe', stdout=open(home / 'events', 'w'))
time.sleep(1.3)
peer = run(
    'target/debug/othersky-pretend', 'live', '--wayland', stdin=sp.PIPE, stdout=sp.PIPE, text=True
)
base = peer.stdout.readline().strip()
assert re.fullmatch(r'OTHERSKY_PRETEND=http://127\.0\.0\.1:\d+', base)
app_env['OTHERSKY_PRETEND'] = base.split('=', 1)[1]
events = (home / 'peer').open('w')


def record():
    for line in peer.stdout:
        print(line, end='', file=events, flush=True)


threading.Thread(target=record, daemon=True).start()
physical = UInput(
    {
        ecodes.EV_REL: [ecodes.REL_X, ecodes.REL_Y],
        ecodes.EV_KEY: [ecodes.BTN_LEFT, ecodes.BTN_MIDDLE, ecodes.BTN_RIGHT],
    },
    devnode='/var/lib/othersky-test/uinput',
    name='othersky-test-mouse',
)
if not physical.device:
    sys.exit('Cannot read the test mouse. Check input group membership.')
app_env['OTHERSKY_TEST_MOUSE'] = '1'
launch()
time.sleep(4)
screens[0].frame()
assert app.poll() is None
with socket.socket(socket.AF_UNIX) as server:
    server.bind(str(home / 'control'))
    server.listen()
    while True:
        conn, _ = server.accept()
        with conn:
            try:
                args = json.loads(conn.makefile().readline())
                command(*args)
                conn.sendall(b'ok\n')
                if args[0] == 'stop':
                    break
            except Exception:
                conn.sendall(traceback.format_exc().encode())
os.killpg(os.getpgrp(), signal.SIGTERM)
