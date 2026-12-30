#!/bin/bash
# From the workspace root. Requires PulseAudio, Xvfb, D-Bus, espeak-ng, curl and Python Tk.
set -eu
if [ "$#" = 0 ]; then
  cargo build --offline -j 2 -p othersky-pretend
  export PRETEND_SERVER=$(realpath "${CARGO_TARGET_DIR:-target}/debug/othersky-pretend")
  export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="bash $(realpath "$0")"
  exec cargo test --offline -j 2 -p othersky-engine --test scenes -- --ignored --nocapture
fi
export HOME=$(mktemp -d /tmp/task.XXXXXXXX)
export CODEX_HOME=$HOME/code XDG_CONFIG_HOME=$HOME/config XDG_CACHE_HOME=$HOME/cache XDG_DATA_HOME=$HOME/data XDG_STATE_HOME=$HOME/state XDG_RUNTIME_DIR=$HOME
export PULSE_SERVER="unix:$HOME/socket"
cat > "$HOME/xdg-open" <<'BROWSER'
#!/bin/bash
case "$1" in
 "$OTHERSKY_PRETEND"/oauth/authorize\?*) exec curl -fsSL --noproxy '*' --max-redirs 1 "$1" >/dev/null ;;
 *) exit 1 ;;
esac
BROWSER
chmod +x "$HOME/xdg-open"
export PATH="$HOME:$PATH"
exec dbus-run-session -- xvfb-run -a -s "-noreset -screen 0 960x600x24 -nolisten tcp" bash -ec '
    export OTHERSKY_PRIVATE_X="$DISPLAY"
    pulseaudio -n --daemonize=yes --exit-idle-time=-1 --load="module-native-protocol-unix socket=$HOME/socket" --load="module-null-sink sink_name=base" --load="module-remap-source master=base.monitor source_name=mic"
    trap "pactl exit" EXIT
    python3 tests/drive.py "$@"
' _ "$@"
