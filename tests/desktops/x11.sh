#!/bin/bash
# Run from a text console on a dedicated VM with no audio devices.
set -euo pipefail
cd "$(dirname "$0")/../.."
here=$PWD/tests/desktops
state=/run/othersky-x11

if (( EUID == 0 )); then
    [[ -n ${SUDO_USER-} && $SUDO_USER != root && -z ${DISPLAY-}${WAYLAND_DISPLAY-} ]]
    systemd-detect-virt --quiet --vm
    ! compgen -G '/dev/snd/pcm*' >/dev/null || { echo 'Disconnect VM audio first'; exit 2; }
    user=(runuser -u "$SUDO_USER" --)
    case $1 in
        setup)
            apt-get update
            apt-get install -y --no-install-recommends rustc cargo build-essential cmake pkg-config \
                clang libclang-dev libssl-dev libpipewire-0.3-dev libwayland-dev libxkbcommon-dev \
                libasound2-dev libpulse-dev libvulkan1 libegl1 mesa-vulkan-drivers libgl1-mesa-dri \
                libfontconfig1-dev libopus-dev git curl ca-certificates dbus-x11 pulseaudio \
                pulseaudio-utils fonts-dejavu-core fonts-noto-color-emoji python3-gi python3-pil \
                iproute2 kmod python3-dbus python3-evdev python3-xlib gir1.2-gtk-4.0 \
                xserver-xorg-core xserver-xorg-video-dummy \
                xserver-xorg-input-evdev xinput xauth x11-utils x11-xserver-utils xdotool wmctrl \
                xfce4-session xfwm4 xfce4-panel xfdesktop4 xfce4-settings xfce4-screensaver \
                xfce4-terminal xfce4-appfinder thunar mousepad inkscape mpv ffmpeg
            [[ -c /dev/uinput ]] || modprobe uinput
            "${user[@]}" env CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 \
                cargo build --locked -j4 -p othersky -p othersky-pretend
            exit ;;
        start)
            [[ ! -e $state && ! -e /tmp/.X87-lock && -c /dev/uinput ]] ||
                { echo 'Stop the previous session or check /dev/uinput'; exit 2; }
            home=$("${user[@]}" mktemp -d /tmp/task.XXXXXXXX)
            echo "$home" > "$state"
            "${user[@]}" env -i HOME="$home" PATH=/usr/bin:/bin ./install.py target/debug/othersky
            "${user[@]}" touch "$home/.Xauthority"
            "${user[@]}" xauth -f "$home/.Xauthority" add :87 . "$(mcookie)"
            nohup unshare --net --pid --fork --kill-child python3 "$here/x11.py" server "$home" "$SUDO_USER" \
                </dev/null >"$home/session.log" 2>&1 &
            for _ in {1..240}; do
                [[ ! -e $home/ready ]] || { echo "$home"; exit; }
                kill -0 "$!" || break
                sleep .1
            done
            tail -20 "$home/session.log"; exit 1 ;;
        stop)
            [[ -f $state ]] || exit 0
            home=$(cat "$state")
            "${user[@]}" touch "$home/stop"
            for _ in {1..100}; do
                [[ ! -e /tmp/.X87-lock ]] && break
                sleep .1
            done
            [[ ! -e /tmp/.X87-lock ]]
            rm "$state"; exit ;;
    esac
    exec "${user[@]}" env -i HOME="$(cat "$state")" USER="$SUDO_USER" PATH=/usr/bin:/bin \
        "$here/x11.sh" "$@"
fi

[[ -f $state && $(cat "$state") == "$HOME" && -O $HOME && -S /tmp/.X11-unix/X87 ]] || { echo 'Use sudo x11.sh'; exit 2; }
export PYTHONDONTWRITEBYTECODE=1 LANG=C.UTF-8 DISPLAY=:87 XAUTHORITY="$HOME/.Xauthority" XDG_RUNTIME_DIR="$HOME/run"
export XDG_SESSION_TYPE=x11 XDG_CURRENT_DESKTOP=XFCE GDK_BACKEND=x11
export XDG_CONFIG_HOME="$HOME/.config" CODEX_HOME="$HOME/code" PATH="$PWD/tests/app:$HOME/.local/bin:$PATH"
export DBUS_SESSION_BUS_ADDRESS=unix:path="$HOME/run/bus" DBUS_SYSTEM_BUS_ADDRESS=unix:path="$HOME/run/system"
export PULSE_SERVER=unix:"$HOME/run/pulse/native" OTHERSKY_TEST_MOUSE=1
export LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS=3
if [[ $1 == session ]]; then
    mkdir -m700 "$XDG_RUNTIME_DIR"
    for address in "$DBUS_SESSION_BUS_ADDRESS" "$DBUS_SYSTEM_BUS_ADDRESS"; do
        dbus-daemon --session --address="$address" --fork
    done
    pulseaudio --daemonize=yes --exit-idle-time=-1
    pactl load-module module-null-sink sink_name=silent
    pactl load-module module-null-sink sink_name=speakers
    pactl load-module module-remap-source master=silent.monitor source_name=mic
    pactl set-default-source mic
    pactl set-default-sink speakers
    install -D /etc/xdg/xfce4/panel/default.xml "$XDG_CONFIG_HOME/xfce4/xfconf/xfce-perchannel-xml/xfce4-panel.xml"
    xrandr --output DUMMY0 --mode 1920x1080 --primary
    mkfifo "$HOME/steps"
    exec 3<>"$HOME/steps"
    target/debug/othersky-pretend live <&3 >"$HOME/live" &
    for _ in {1..100}; do grep -q '^OTHERSKY_PRETEND=http://127.0.0.1:' "$HOME/live" && break; sleep .1; done
fi
read -r endpoint <"$HOME/live"
[[ $endpoint == OTHERSKY_PRETEND=http://127.0.0.1:* ]]
export OTHERSKY_PRETEND=${endpoint#*=}
case $1 in
    session)
        # install.py enables login. Xfce must inherit the loopback address before it starts.
        dbus-update-activation-environment OTHERSKY_PRETEND
        xfce4-session >"$HOME/desktop.log" 2>&1 &
        for _ in {1..100}; do wmctrl -m >/dev/null 2>&1 && break; sleep .1; done
        sleep 2
        # Reuse the same GTK target with its private-display guard set to our X server.
        sed -e "s/'WAYLAND_DISPLAY'/'DISPLAY'/" -e "s/'wayland'/'x11'/" -e 's/Wayland/X11/' \
            "$here/window.py" >"$HOME/window.py"
        python3 "$HOME/window.py" org.othersky.Target >"$HOME/events" &
        for _ in {1..120}; do
            if grep -q '"paint"' "$HOME/events" &&
                xdotool search --onlyvisible --name '^Othersky sky$' >/dev/null; then
                sleep .7; touch "$HOME/ready"; wait; exit
            fi
            sleep .1
        done
        tail "$HOME/desktop.log"; exit 1 ;;
    lock|unlock)
        action=(Lock)
        if [[ $1 == unlock ]]; then action=(SetActive boolean:false); fi
        dbus-send --session --print-reply --dest=org.xfce.ScreenSaver /org/xfce/ScreenSaver \
            "org.xfce.ScreenSaver.${action[0]}" "${action[@]:1}" ;;
    plug) xrandr --addmode DUMMY1 1280x960
          xrandr --output DUMMY1 --mode 1280x960 --right-of DUMMY0 ;;
    unplug) xrandr --output DUMMY1 --off ;;
    run) shift; exec "$@" ;;
    *) exec python3 "$here/x11.py" "$@" ;;
esac
