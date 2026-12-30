#!/bin/bash
set -eu
export OUTER=$DISPLAY
inner=:$((10000+${DISPLAY#:}))
xauth add "$inner" . "$(mcookie)"
Xephyr "$inner" -auth "$XAUTHORITY" -noreset -nolisten tcp -screen 960x600 -no-host-grab &
nested=$!
trap 'kill "$nested" 2>/dev/null || true' EXIT
export DISPLAY=$inner
for i in {1..100}; do
    kill -0 "$nested"
    if xdpyinfo >/dev/null 2>&1; then break; fi
    sleep .05
done
xdpyinfo >/dev/null
xfwm4 --compositor=off &
for i in {1..100}; do
    if xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id'; then break; fi
    sleep .05
done
picom --backend xrender --config /dev/null &
compositor=$!
pulseaudio -n --daemonize=no --exit-idle-time=-1 \
    --load="module-native-protocol-unix socket=$HOME/socket" \
    --load="module-null-sink sink_name=base" \
    --load="module-remap-source master=base.monitor source_name=mic" &
audio=$!
trap 'kill "$audio" "$nested" 2>/dev/null || true' EXIT
for i in {1..100}; do
    if pactl info >/dev/null 2>&1; then break; fi
    sleep .05
done
pactl info >/dev/null
kill -0 "$compositor"
xsetroot -solid '#909090'
/usr/bin/python3 -B tests/app/drive.py "$@" 2>&1
