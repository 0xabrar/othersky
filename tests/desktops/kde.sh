#!/bin/bash
# Private Plasma 6 session. Run as a disposable VM user, never in a real desktop.
set -euo pipefail
cd "$(dirname "$0")/../.."
action=${1:?See tests/desktops/kde.md}
shift
[[ $EUID != 0 && -z ${DISPLAY-}${WAYLAND_DISPLAY-} ]] || exit 2
if [[ $action == setup ]]; then
    if [[ ! -f /etc/othersky-test-vm ]]; then
        bash tests/desktops/setup.sh kde
        sudo usermod -aG video "$USER"
    fi
    packages=(plasma-desktop plasma-workspace plasma-wayland-protocols libdrm-dev
        kde-config-screenlocker breeze kglobalacceld systemsettings konsole kate inkscape kolourpaint)
    missing=()
    for pkg in "${packages[@]}"; do
        [[ $(dpkg-query -W -f='${db:Status-Status}' "$pkg" 2>/dev/null) == installed ]] || missing+=("$pkg")
    done
    if (( ${#missing[@]} )); then sudo apt-get install -y "${missing[@]}"; fi
    export PATH="$HOME/.cargo/bin:$PATH" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
    cargo build --locked -j4 -p othersky -p othersky-pretend
    exit
fi
[[ -f /etc/othersky-test-vm ]] || exit 2
state=$HOME/.othersky-kde-test
if [[ $action == start ]]; then
    [[ ! -e $state ]] || { echo 'Run stop first' >&2; exit 1; }
    home=$(mktemp -d /tmp/task.XXXXXXXX)
    echo "$home" > "$state"
    echo "$home"
    mkdir -p "$home"/{run,.local/share/applications,.config/xdg-desktop-portal}
    chmod 700 "$home/run"
    HOME="$home" ./install.py target/debug/othersky
    cd "$home"
    xml=/usr/share/plasma-wayland-protocols/fake-input.xml
    wayland-scanner client-header "$xml" fake.h
    wayland-scanner private-code "$xml" fake.c
    gcc -I. -x c - fake.c -lwayland-client -o kde-input <<'C'
#include <wayland-client.h>
#include "fake.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static struct org_kde_kwin_fake_input *input;
static void add(void *data, struct wl_registry *reg, uint32_t id, const char *iface, uint32_t v) {
    if (!strcmp(iface, org_kde_kwin_fake_input_interface.name))
        input = wl_registry_bind(reg,id,&org_kde_kwin_fake_input_interface,v<5?v:5);
}
static void del(void *data, struct wl_registry *reg, uint32_t id) {}
int main(int argc, char **argv) {
    struct wl_display *d = wl_display_connect(NULL);
    if (!d) return 2;
    struct wl_registry *reg = wl_display_get_registry(d);
    const struct wl_registry_listener listener = {add,del};
    wl_registry_add_listener(reg,&listener,NULL);
    wl_display_roundtrip(d);
    if (!input) return 3;
    org_kde_kwin_fake_input_authenticate(input,"Othersky test","Isolated VM");
    for (int i=1; i<argc; i++) {
        int x,y;
        if (sscanf(argv[i],"%d,%d",&x,&y)==2)
            org_kde_kwin_fake_input_pointer_motion_absolute(input,wl_fixed_from_int(x),wl_fixed_from_int(y));
        else if (!strcmp(argv[i],"takeover"))
            org_kde_kwin_fake_input_pointer_motion(input,wl_fixed_from_int(60),0);
        else if (sscanf(argv[i],"b%d:%d",&x,&y)==2) org_kde_kwin_fake_input_button(input,x,y);
        else if (sscanf(argv[i],"k%d:%d",&x,&y)==2) org_kde_kwin_fake_input_keyboard_key(input,x,y);
        else if (sscanf(argv[i],"w%d",&x)==1) usleep(x*1000);
        else return 4;
        if (wl_display_roundtrip(d)<0) return 5;
    }
}
C
    # KWin matches the executable against its desktop entry for both protocols.
    cp /usr/bin/python3 kde-shot
    for tool in kde-input kde-shot; do
        {
            printf '[Desktop Entry]\nType=Application\nName=%s\nExec=%s/%s\n' "$tool" "$home" "$tool"
            if [[ $tool == kde-input ]]; then echo X-KDE-Wayland-Interfaces=org_kde_kwin_fake_input
            else echo X-KDE-DBUS-Restricted-Interfaces=org.kde.KWin.ScreenShot2; fi
        } > ".local/share/applications/$tool.desktop"
    done
    # Software rendering on virtual virtio needs the primary node for dumb buffers.
    cp /usr/bin/kwin_wayland .
    gcc -shared -fPIC -I/usr/include/libdrm -x c - -ldl -o virtual.so <<'C'
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <string.h>
#include <xf86drm.h>
__attribute__((constructor)) static void compositor_only(void) { unsetenv("LD_PRELOAD"); }
int drmGetDevices2(uint32_t flags, drmDevicePtr *devices, int max) {
    int (*real)(uint32_t,drmDevicePtr*,int)=dlsym(RTLD_NEXT,"drmGetDevices2");
    int n=real(flags,devices,max);
    for (int i=0; i<n && i<max; i++) {
        drmDevicePtr dev=devices[i];
        if ((dev->available_nodes & 5)==5 && !strcmp(dev->nodes[DRM_NODE_RENDER],"/dev/dri/renderD128"))
            strcpy(dev->nodes[DRM_NODE_RENDER],dev->nodes[DRM_NODE_PRIMARY]);
    }
    return n;
}
C
    cd - >/dev/null
    nohup env -i HOME="$home" USER="$(id -un)" PATH="$home/.local/bin:$PWD/tests/app:/usr/bin:/bin" \
        LANG=C.UTF-8 XDG_RUNTIME_DIR="$home/run" XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=KDE \
        KDE_SESSION_VERSION=6 QT_QPA_PLATFORM=wayland QT_QUICK_BACKEND=software GDK_BACKEND=wayland \
        GTK_A11Y=none LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS=3 dbus-run-session -- \
        bash tests/desktops/kde.sh session "${1:-1}" </dev/null >"$home/session.log" 2>&1 &
    pid=$!
    for i in {1..200}; do
        if [[ -e $home/ready ]]; then exit; fi
        kill -0 "$pid" 2>/dev/null || break
        sleep .1
    done
    tail "$home/session.log" >&2
    exit 1
fi

if [[ $action == session ]]; then
    [[ $HOME == /tmp/task.???????? && $XDG_RUNTIME_DIR == "$HOME/run" ]]
    printf '[preferred]\ndefault=kde;gtk;\n' > "$HOME/.config/xdg-desktop-portal/portals.conf"
    export PULSE_SERVER="unix:$XDG_RUNTIME_DIR/pulse/native" PULSE_SOURCE=mic PULSE_SINK=speakers
    pipewire &
    pipewire-pulse &
    wireplumber &
    for i in {1..100}; do pactl info >/dev/null 2>&1 && break; sleep .1; done
    pactl load-module module-null-sink sink_name=silent
    pactl load-module module-null-sink sink_name=speakers
    pactl load-module module-remap-source master=silent.monitor source_name=mic
    pactl set-default-source mic
    pactl set-default-sink speakers
    LD_PRELOAD="$HOME/virtual.so" "$HOME/kwin_wayland" --virtual --width 1280 --height 720 --output-count "$1" &
    kwin=$!
    for i in {1..100}; do
        for sock in "$XDG_RUNTIME_DIR"/wayland-*; do
            if [[ -S $sock ]]; then export WAYLAND_DISPLAY=${sock##*/}; break 2; fi
        done
        sleep .1
    done
    dbus-update-activation-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE KDE_SESSION_VERSION
    /usr/libexec/xdg-desktop-portal --replace &
    mkfifo "$HOME/steps"
    target/debug/othersky-pretend live --wayland <>"$HOME/steps" >"$HOME/peer" &
    for i in {1..100}; do [[ -s $HOME/peer ]] && break; sleep .05; done
    read -r peer < "$HOME/peer"
    [[ $peer == OTHERSKY_PRETEND=http://127.0.0.1:* ]]
    export "$peer"
    export -p > "$HOME/env"
    python3 -B tests/desktops/window.py org.othersky.Probe >"$HOME/events" &
    sleep 1
    gio launch "$HOME/.config/autostart/org.othersky.Othersky.desktop"
    sleep 5
    touch "$HOME/ready"
    wait "$kwin"
    exit
fi

home=$(cat "$state")
[[ $home == /tmp/task.???????? && -O $home && ! -L $home ]]
if [[ $action == stop ]]; then
    # Processes started via D-Bus can outlive the compositor.
    python3 - "$home" <<'PY'
from pathlib import Path
import os, signal, sys, time
tag = b'XDG_RUNTIME_DIR=' + os.fsencode(sys.argv[1]) + b'/run'
for sig in (signal.SIGTERM, signal.SIGKILL):
    for proc in Path('/proc').glob('[0-9]*'):
        try:
            if proc.stat().st_uid == os.getuid() and tag in (proc/'environ').read_bytes().split(b'\0'):
                os.kill(int(proc.name), sig)
        except OSError:
            pass
    time.sleep(.5)
PY
    rm -f "$home/.local/share/othersky/bin/othersky" "$home/kde-shot" "$home/kwin_wayland"
    unlink "$state"
    exit
fi
source "$home/env"
case $action in
    shot)
        "$home/kde-shot" - "$1" <<'PY'
import dbus, sys, tempfile, time
from PIL import Image
name = 'org.kde.KWin.ScreenShot2'
api = dbus.Interface(dbus.SessionBus().get_object(name, '/org/kde/KWin/ScreenShot2'), name)
with tempfile.TemporaryFile() as f:
    info = api.CaptureWorkspace(dbus.Dictionary({'include-cursor':True,'native-resolution':True}, signature='sv'),
                                dbus.types.UnixFd(f.fileno()))
    for _ in range(100):
        if f.tell() >= info['stride'] * info['height']:
            break
        time.sleep(.01)
    f.seek(0)
    im = Image.frombytes('RGBA', (info['width'], info['height']), f.read(), 'raw', 'BGRA', info['stride'])
    im.convert('RGB').save(sys.argv[1])
PY
        ;;
    takeover) "$home/kde-input" takeover ;;
    human|click|right|move|drag|type|key|hold|lock|unlock)
        python3 - "$action" "$@" 3<&0 <<'PY'
import os, sys
from evdev import ecodes
cmd, *args = sys.argv[1:]
ops = [os.environ['HOME'] + '/kde-input']
def chord(name, ms=40):
    keys = [ecodes.ecodes['KEY_' + k.upper()] for k in name.split('+')]
    ops.extend(f'k{k}:1' for k in keys)
    ops.append(f'w{ms}')
    ops.extend(f'k{k}:0' for k in reversed(keys))
    ops.append('w35')
if cmd == 'lock':
    chord('leftmeta+l')
elif cmd in ('key', 'hold'):
    chord(args[0], round(1000*float(args[1])) if cmd == 'hold' else 40)
elif cmd in ('type', 'unlock'):
    low = "1234567890-=[];'/.,\\`"
    high = '!@#$%^&*()_+{}:"?><|~'
    names = '1 2 3 4 5 6 7 8 9 0 minus equal leftbrace rightbrace semicolon apostrophe slash dot comma backslash grave'.split()
    mapping = dict(zip(low,names)) | dict(zip(high,names)) | {' ':'space','\n':'enter','\t':'tab'}
    if cmd == 'unlock':
        args = [os.fdopen(3).readline().strip()]
        if not args[0]: sys.exit('Supply the disposable greeter test string on stdin')
        ops.extend(['640,360','w500'])
    for char in args[0]:
        chord(('leftshift+' if char.isupper() or char in high else '') + mapping.get(char,char))
    if cmd == 'unlock':
        chord('enter')
else:
    x,y,*end = map(int,args)
    ops.extend([f'{x},{y}','w60',f'{x},{y}'])
    if cmd != 'move':
        button = 273 if cmd == 'right' else 272
        ops.extend(['w1050',f'b{button}:1','w55'])
        if cmd == 'drag':
            for i in range(1,31):
                ops.extend([f'{round(x+(end[0]-x)*i/30)},{round(y+(end[1]-y)*i/30)}',f'w{int(end[2]) if len(end)>2 else 25}'])
            ops.extend([f'{end[0]},{end[1]}','w70'])
        ops.append(f'b{button}:0')
os.execv(ops[0],ops)
PY
        ;;
    unplug) kscreen-doctor output.2.disable ;;
    plug) kscreen-doctor output.2.enable output.2.position.1280,0 ;;
    skydive)
        python3 - "$1" <<'PY'
import json, os, sys
from pathlib import Path
home = Path.home()
state = None
for line in (home/'peer').read_text().splitlines(keepends=True)[1:]:
    if not line.endswith('\n'): continue
    event = json.loads(line)['event']
    if event in ('open','end'):
        state = event
if state != 'open':
    sys.exit('Start sharing first')
with os.fdopen(os.open(home/'steps', os.O_WRONLY|os.O_NONBLOCK), 'w') as stream:
    os.set_blocking(stream.fileno(), True)
    for item in json.loads(Path(sys.argv[1]).read_text()):
        print(json.dumps(item), file=stream)
PY
        ;;
    seen) cat "$home/events"; tail -n +2 "$home/peer" ;;
    place)
        python3 - "$@" <<'PY'
import dbus, json, sys, tempfile, time
name, *rect = sys.argv[1:]
x,y,w,h = map(int,rect)
bus = dbus.SessionBus()
manager = dbus.Interface(bus.get_object('org.kde.KWin','/Scripting'), 'org.kde.kwin.Scripting')
with tempfile.NamedTemporaryFile(mode='w', suffix='.js') as f:
    f.write(f"""
    for (const win of workspace.windowList()) {{
        if (win.resourceClass === {json.dumps(name)}) {{
            win.fullScreen = false;
            win.setMaximize(false, false);
            win.frameGeometry = {{x:{x},y:{y},width:{w},height:{h}}};
            workspace.activeWindow = win;
        }}
    }}
    """)
    f.flush()
    i = manager.loadScript(f.name)
    try:
        dbus.Interface(bus.get_object('org.kde.KWin',f'/Scripting/Script{i}'),'org.kde.kwin.Script').run()
        time.sleep(.35)
    finally:
        manager.unloadScript(f.name)
PY
        ;;
    run) exec "$@" ;;
    *) echo "Unknown command $action" >&2; exit 2 ;;
esac
