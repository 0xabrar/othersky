#!/bin/bash
set -euo pipefail
if [ "$#" = 0 ]; then
  export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="bash $(realpath "$0")"
  exec cargo test --release -p othersky-senses -j 2 --test private -- --ignored --nocapture
fi
unset WAYLAND_DISPLAY WAYLAND_SOCKET
export XDG_SESSION_TYPE=x11
export HOME=$(mktemp -d /tmp/task.XXXXXXXX)
export CODEX_HOME=$HOME/code XDG_CONFIG_HOME=$HOME/config XDG_CACHE_HOME=$HOME/cache XDG_DATA_HOME=$HOME/data XDG_RUNTIME_DIR=$HOME OTHERSKY_PRIVATE=yes
for size in 1920x1080 3840x2160; do
  dbus-run-session -- xvfb-run -a -s "-noreset -screen 0 ${size}x24" "$@" virtual_desktop
done
export PULSE_SERVER="unix:$HOME/socket"
dbus-run-session -- xvfb-run -a bash -ec '
  pulseaudio -n --daemonize=yes --exit-idle-time=-1 --load="module-native-protocol-unix socket=$HOME/socket" --load="module-null-sink sink_name=base" --load="module-remap-source master=base.monitor source_name=mic"
  trap "pactl exit" EXIT
  "$@" private_sound
' _ "$@"
