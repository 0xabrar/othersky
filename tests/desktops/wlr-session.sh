#!/bin/bash
# Sourced by the desktop driver, including inside its private D-Bus session.
set -euo pipefail
umask 077
driver=$(realpath "$0")
root=$(dirname "$driver")/../..
bindir=$(realpath -m "${CARGO_TARGET_DIR:-$root/target}")/debug
state=$bindir/$desktop-session
target=$root/tests/desktops/window.py
pointer=$root/tests/desktops/wlr-pointer.py

launch() {
    local name=$1
    shift
    nohup "$@" >"$HOME/$name.log" 2>&1 </dev/null &
    echo "$!" >"$HOME/$name.pid"
}

wait_for() {
    for _ in {1..200}; do "$@" && return 0; sleep .1; done
    echo "Timed out waiting for $* in $HOME" >&2
    return 1
}

session() {
    cd "$HOME"
    mkdir -p .config/xdg-desktop-portal
    printf '[preferred]\ndefault=%s;gtk;\n' "$portal" >.config/xdg-desktop-portal/portals.conf
    launch audio pipewire
    wait_for test -S "$XDG_RUNTIME_DIR/pipewire-0"
    launch pulse pipewire-pulse
    launch policy wireplumber
    wait_for pactl info >/dev/null
    pactl load-module module-null-sink sink_name=silent
    pactl load-module module-null-sink sink_name=speakers
    pactl load-module module-remap-source master=silent.monitor source_name=mic
    wait_for bash -c 'pactl list short sources | grep -qw mic'
    pactl set-default-source mic
    pactl set-default-sink speakers
    export PULSE_SOURCE=mic PULSE_SINK=speakers
    compositor
    dbus-update-activation-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE \
        ${NIRI_SOCKET:+NIRI_SOCKET} ${HYPRLAND_INSTANCE_SIGNATURE:+HYPRLAND_INSTANCE_SIGNATURE} ${SWAYSOCK:+SWAYSOCK}
    launch portal /usr/libexec/xdg-desktop-portal --replace
    launch target python3 -B "$target" org.othersky.Target
    wait_for grep -q '"paint"' target.log
    mkfifo steps
    exec 3<>steps
    "$bindir/othersky-pretend" live --wayland <&3 >peer.log 2>peer.err &
    echo "$!" >peer.pid
    wait_for grep -q '^OTHERSKY_PRETEND=http://127.0.0.1:' peer.log
    read -r address <peer.log
    export "$address"
    python3 "$root/install.py" "$bindir/othersky"
    launch app "$app" --log --login
    sleep 3
    kill -0 "$(cat app.pid)"
    export -p >environment
    touch ready
    wait
}

mouse() {
    read -r width height < <(extent)
    python3 "$pointer" "$width" "$height" "$@"
}

case $1 in
    setup)
        "$root/tests/desktops/setup.sh" "$package"
        sudo apt-get install -y --no-install-recommends grim jq swaylock inkscape mousepad foot wtype "${extras[@]}"
        exit ;;
    start)
        [[ $EUID != 0 && -f /etc/othersky-test-vm && -z ${DISPLAY-}${WAYLAND_DISPLAY-}${WAYLAND_SOCKET-} ]]
        ! compgen -G '/dev/snd/pcm*' >/dev/null || exit 2
        mkdir "$state" || { echo "Stop the previous $desktop session first" >&2; exit 1; }
        home=$(mktemp -d /tmp/task.XXXXXXXX)
        echo "$home" >"$state/home"
        mkdir "$home/run"
        echo "$home"
        nohup setsid env -i PATH="$root/tests/app:/usr/bin:/bin" HOME="$home" USER="$(id -un)" \
            LANG=C.UTF-8 XDG_RUNTIME_DIR="$home/run" XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP="$desktop" \
            CODEX_HOME="$home/code" GDK_BACKEND=wayland GTK_A11Y=none LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS=2 \
            OTHERSKY_TEST_MOUSE=1 CARGO_TARGET_DIR="$(dirname "$bindir")" \
            dbus-run-session -- bash "$driver" _session >"$home/session.log" 2>&1 </dev/null &
        echo "$!" >"$state/group"
        wait_for test -f "$home/ready" || { cat "$home/session.log"; exit 1; }
        exit ;;
    _session)
        app=$HOME/.local/share/othersky/bin/othersky
        session
        exit ;;
esac
home=$(cat "$state/home")
[[ $home == /tmp/task.???????? && -O $home ]]
if [[ $1 == stop ]]; then
    group=$(cat "$state/group")
    [[ $group =~ ^[1-9][0-9]+$ ]]
    kill -- "-$group" 2>/dev/null || :
    unlink "$state/home"
    unlink "$state/group"
    rmdir "$state"
    exit
fi
source "$home/environment"
app=$HOME/.local/share/othersky/bin/othersky
case $1 in
    home) echo "$HOME" ;;
    shot) grim -c "$2" ;;
    click|right|move|drag|human) mouse "$@" ;;
    takeover) mouse takeover 0 0 ;;
    type) wtype -- "$2" ;;
    key|hold)
        if declare -F keyboard >/dev/null; then keyboard "$2" "${3:-0.07}"; exit; fi
        IFS=+ read -ra keys <<<"$2"
        args=()
        for mod in "${keys[@]:0:${#keys[@]}-1}"; do args+=(-M "$mod"); done
        wtype "${args[@]}" -P "${keys[-1]}" \
            -s "$(awk -v s="${3:-0.07}" 'BEGIN{print int(1000*s)}')" -p "${keys[-1]}" ;;
    skydive) timeout 10 jq -c '.[]' "$2" >"$HOME/steps" ;;
    seen) cat "$HOME/target.log" "$HOME/peer.log" "$HOME/peer.err" ;;
    lock) lock ;;
    unlock) kill -USR1 "$(cat "$HOME/lock.pid")" ;;
    plug|unplug) outputs "$@" ;;
    run) shift; exec "$@" ;;
    *) echo "Unknown command $1" >&2; exit 2 ;;
esac
