#!/bin/bash
# CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="bash crates/hands/tests/places.sh" cargo test -p othersky --bin othersky
set -euo pipefail
home=$(mktemp -d /tmp/task.XXXXXXXX)
export HOME="$home" CODEX_HOME="$home/code" XDG_CONFIG_HOME="$home/config" XDG_STATE_HOME="$home/state" XDG_RUNTIME_DIR="$home" XDG_DATA_HOME="$home/data" XDG_CACHE_HOME="$home/cache"
export LP_NUM_THREADS=2 XDG_SESSION_TYPE=x11
unset WINIT_X11_SCALE_FACTOR WAYLAND_DISPLAY
run_matrix() {
    xrandr --listmonitors
    for dpi in 192 144 96; do
        echo "Xft.dpi: $dpi" | xrdb -merge
        echo "dpi=$dpi origin=$2"
        PLACES_DPI="$dpi" PLACES_DISPLAY="$DISPLAY" PLACES_LEFT="$2" timeout 45 dbus-run-session -- "$1" --ignored --exact limits::tests::private_windows --nocapture 2>&1 | tee "$HOME/probe.log"
        grep -q "^private windows passed" "$HOME/probe.log"
    done
}
if [[ ${2-} == single ]]; then
    run_matrix "$1" 0
    exit
fi
xvfb-run -a -n "$((10000 + RANDOM % 15000))" -s "-screen 0 1280x960x24 -noreset -nolisten tcp" bash "$0" "$1" single

# Xvfb has only one CRTC. Rune needs a real second output to exercise an offset primary.
cat > "$home/display.conf" <<'CONFIG'
Section "ServerFlags"
    Option "AutoAddDevices" "false"
    Option "AutoAddGPU" "false"
    Option "AllowMouseOpenFail" "true"
EndSection
Section "Device"
    Identifier "dummy"
    Driver "dummy"
    VideoRam 256000
EndSection
Section "Monitor"
    Identifier "monitor"
    HorizSync 5-200
    VertRefresh 5-200
EndSection
Section "Screen"
    Identifier "screen"
    Device "dummy"
    Monitor "monitor"
    DefaultDepth 24
    SubSection "Display"
        Depth 24
        Modes "1280x960"
        Virtual 2560 960
    EndSubSection
EndSection
CONFIG
export DISPLAY=:$((10000 + RANDOM % 15000))
export XAUTHORITY="$home/auth"
touch "$XAUTHORITY"
xauth add "$DISPLAY" . "$(mcookie)"
/usr/lib/xorg/Xorg "$DISPLAY" -config "$home/display.conf" -logfile "$home/X.log" -noreset -nolisten tcp -auth "$XAUTHORITY" >"$home/server.log" 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
for i in {1..100}; do
    if xdpyinfo >/dev/null 2>&1; then break; fi
    kill -0 "$server" || { tail -30 "$home/server.log"; exit 1; }
    sleep .05
done
xrandr --output DUMMY0 --mode 1280x960 --primary
# Force a resize before returning to Virtual, or the dummy driver can keep a 1280-wide root.
xrandr --fb 2048x960
xrandr --fb 2560x960
xrandr --addmode DUMMY1 1280x960
xrandr --output DUMMY1 --mode 1280x960 --right-of DUMMY0 --primary
run_matrix "$1" 1280
