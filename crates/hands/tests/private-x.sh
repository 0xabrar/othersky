#!/bin/bash
# From the workspace root on x86_64 Linux:
# CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="bash $PWD/crates/hands/tests/private-x.sh" cargo test -p othersky-hands --test x11
set -eu
tmp=$(mktemp -d /tmp/task.XXXXXXXX)
unset WAYLAND_DISPLAY WAYLAND_SOCKET
export XDG_SESSION_TYPE=x11
export HOME="$tmp" CODEX_HOME="$tmp/codex" XDG_RUNTIME_DIR="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" XDG_CACHE_HOME="$tmp/cache" XDG_STATE_HOME="$tmp/state"
mkdir -p "$XDG_DATA_HOME/applications"
printf "[Desktop Entry]\nCategories=TerminalEmulator;\nStartupWMClass=FixtureClass\n" > "$XDG_DATA_HOME/applications/class.desktop"
printf "[Desktop Entry]\nCategories=TerminalEmulator;\nExec=/opt/bin/fixture-program %%U\n" > "$XDG_DATA_HOME/applications/program.desktop"
xvfb-run -a -s "-screen 0 800x600x24 -nolisten tcp" dbus-run-session -- bash -ec '
    nested=:$((500 + RANDOM % 20000))
    Xephyr "$nested" -screen 640x480 -noreset -nolisten tcp -displayfd 3 3>"$HOME/ready" &
    server=$!
    for i in {1..100}; do
        kill -0 "$server"
        if test -s "$HOME/ready"; then break; fi
        sleep .03
    done
    test -s "$HOME/ready"
    HANDS_OUTER="$DISPLAY" HANDS_PRIVATE_X="$nested" DISPLAY="$nested" "$1" --ignored --nocapture real_source
    kill "$server"
' _ "$1"
xvfb-run -a -s "-screen 0 800x600x24 -nolisten tcp" dbus-run-session -- bash -ec '
    xfwm4 --compositor=off &
    for i in {1..100}; do
        if xprop -root _NET_SUPPORTED | grep -q _NET_CURRENT_DESKTOP; then break; fi
        sleep .03
    done
    setxkbmap fr
    xinput create-master Other
    # Keep desktop launchers out of the no-launcher case.
    ln -s "$(command -v setxkbmap)" "$HOME/setxkbmap"
    PATH="$HOME" HANDS_PRIVATE_X="$DISPLAY" "$1" --ignored --nocapture received_input
' _ "$1"
xvfb-run -a -s "-retro -noreset -screen 0 640x480x24 -fbdir $tmp -nolisten tcp" dbus-run-session -- bash -ec '
    xsetroot -solid black -cursor_name left_ptr
    HANDS_PRIVATE_X="$DISPLAY" "$1" --ignored --nocapture --exact borrowed_cursor
' _ "$1"
