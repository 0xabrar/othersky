#!/bin/bash
set -eu
desktop=niri
package=sway
portal=gnome
extras=(drawing mpv swayidle xdg-desktop-portal-gnome libinput-dev libdisplay-info-dev libgbm-dev libseat-dev
        libpango1.0-dev libudev-dev libsystemd-dev libpixman-1-dev libdrm-dev)
keyboard() {
    if [[ $1 == *+* ]]; then
        python3 "$root/tests/desktops/niri-key.py" "$@"
    else
        wtype -P "$1" -s "$(awk -v s="$2" 'BEGIN{print int(1000*s)}')" -p "$1"
    fi
}
compositor() {
    printf 'output * mode 1280x720 scale 1\ndefault_border none\nxwayland disable\n' >outer.conf
    launch outer env WLR_BACKENDS=headless WLR_RENDERER=pixman sway -c "$HOME/outer.conf"
    wait_for test -S "$XDG_RUNTIME_DIR/wayland-1"
    launch niri env WAYLAND_DISPLAY=wayland-1 PATH="/usr/local/bin:$PATH" niri
    export WAYLAND_DISPLAY=wayland-2
    export NIRI_SOCKET="$XDG_RUNTIME_DIR/niri.wayland-2.$(cat niri.pid).sock"
    wait_for test -S "$NIRI_SOCKET"
    sleep 1
    python3 "$root/tests/desktops/niri-key.py" esc .06
    sleep 6  # Let the first-run configuration notice clear the sky.
}
extent() { niri msg -j outputs | jq -r '.[].logical | "\(.width) \(.height)"'; }
lock() { launch lock swaylock -c 123456; }
outputs() { echo "Nested Niri has one fixed output" >&2; return 2; }
if [[ ${1-} == setup ]]; then
    (source "$(dirname "$0")/wlr-session.sh")
    if ! command -v niri >/dev/null; then
        "$HOME/.cargo/bin/cargo" install --locked --git https://github.com/niri-wm/niri --tag v26.04 niri || exit 1
        sudo install "$HOME/.cargo/bin/niri" /usr/local/bin/niri
    fi
    exit
fi
source "$(dirname "$0")/wlr-session.sh"
