#!/bin/bash
# From the workspace root on x86_64 Linux:
# CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="bash $PWD/crates/shortcuts/tests/private.sh" cargo test -p othersky-shortcuts --test x11
# Xephyr turns what happens on the outer screen into the presses of a real keyboard.
set -eu
home=$(mktemp -d /tmp/task.XXXXXXXX)
unset WAYLAND_DISPLAY WAYLAND_SOCKET
export HOME="$home" XDG_CONFIG_HOME="$home/config" XDG_STATE_HOME="$home/state" XDG_RUNTIME_DIR="$home"
# Xfce tells which app has some keys.
cat >"$home/xfconf-query" <<'X'
#!/bin/sh
echo "/commands/custom/<Primary><Alt>k      /usr/bin/flame-shot gui"
X
chmod +x "$home/xfconf-query"
export PATH="$home:$PATH"
xvfb-run -a -s "-screen 0 800x600x24 -nolisten tcp" bash -ec '
    nested=:$((500 + RANDOM % 20000))
    Xephyr "$nested" -screen 640x480 -noreset -nolisten tcp -displayfd 3 3>"$HOME/ready" &
    server=$!
    trap "kill $server" EXIT
    for i in {1..100}; do
        kill -0 "$server"
        if test -s "$HOME/ready"; then break; fi
        sleep .03
    done
    test -s "$HOME/ready"
    OUTER="$DISPLAY" DISPLAY="$nested" "$1" --ignored --nocapture
' _ "$1"
