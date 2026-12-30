#!/bin/bash
# Debian 13 test VM, from a text console as an unprivileged user.
set -euo pipefail
[[ $EUID != 0 && -z ${DISPLAY-}${WAYLAND_DISPLAY-} ]] || exit 2
export CALL_DIR=$PWD
cd "$(dirname "$0")/../.."
here=tests/desktops
if [[ $1 == setup ]]; then
    packages=(gnome-shell gnome-settings-daemon gnome-control-center xwayland xdg-desktop-portal
        xdg-desktop-portal-gnome xdg-desktop-portal-gtk dbus-x11 pipewire pipewire-pulse
        wireplumber pulseaudio-utils mesa-vulkan-drivers libgl1-mesa-dri
        python3-gi python3-dbus python3-pil python3-evdev python3-gst-1.0 gir1.2-gtk-4.0
        gstreamer1.0-pipewire gstreamer1.0-plugins-good gstreamer1.0-plugins-base
        foot inkscape gnome-text-editor ffmpeg desktop-file-utils fonts-dejavu-core
        git build-essential clang cmake pkg-config libclang-dev libssl-dev libopus-dev
        libpipewire-0.3-dev libwayland-dev libxkbcommon-dev libasound2-dev libpulse-dev
        libfontconfig1-dev libvulkan1 libegl1)
    if ! dpkg-query -W "${packages[@]}" >/dev/null 2>&1; then
        sudo apt-get update
        sudo apt-get install -y --no-install-recommends "${packages[@]}"
    fi
    # Keep the VM's /dev permissions intact. The test user alone can open this alias.
    if [[ ! -c /var/lib/othersky-test/uinput ]]; then
        [[ -c /dev/uinput ]] || sudo modprobe uinput
        sudo install -d /var/lib/othersky-test
        sudo mknod -m 600 /var/lib/othersky-test/uinput c 10 223
        sudo chown "$USER" /var/lib/othersky-test/uinput
    fi
    if [[ ! -r /dev/input/event0 ]]; then
        sudo usermod -aG input "$USER"
        echo 'Log out and in again for input group membership before start.'
    fi
    CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked -j 4 -p othersky -p othersky-pretend
    git rev-parse HEAD
    dpkg-query -W gnome-shell mutter-common xwayland xdg-desktop-portal-gnome
    exit
fi
if [[ $1 != _session ]]; then
    exec python3 -B "$here/gnome.py" "$@"
fi
[[ $HOME == /tmp/task.???????? && $XDG_RUNTIME_DIR == "$HOME/run" && -n $DBUS_SESSION_BUS_ADDRESS ]]
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" XDG_SESSION_ID=c1
python3 -u "$here/gnome_services.py" &
sleep .5
gsettings set org.gnome.desktop.screensaver lock-enabled true
gsettings set org.gnome.desktop.screensaver lock-delay 0
if [[ $2 == 1.5 ]]; then
    gsettings set org.gnome.mutter experimental-features "['scale-monitor-framebuffer']"
fi
pipewire &
sleep .4
pipewire-pulse &
wireplumber &
for _ in {1..100}; do pactl info >/dev/null 2>&1 && break; sleep .1; done
sleep .6
pactl load-module module-null-sink sink_name=silent
pactl load-module module-null-sink sink_name=speakers
pactl load-module module-remap-source master=silent.monitor source_name=mic
sleep .5
pactl set-default-source mic
pactl set-default-sink speakers
export PULSE_SOURCE=mic PULSE_SINK=speakers
# Reserve :0 so X11 clients can't silently attach to a fallback display.
printf '%10d\n' "$$" >"$HOME/reserved"
[[ -e /tmp/.X0-lock ]] || ln -T "$HOME/reserved" /tmp/.X0-lock
case "$2" in
    1.5) mode=1920x1080 ;;
    2) mode=2560x1440 ;;
    *) mode=1280x720 ;;
esac
gnome-shell --headless --virtual-monitor "$mode" --sm-disable &
shell=$!
for _ in {1..200}; do
    kill -0 "$shell"
    for sock in "$XDG_RUNTIME_DIR"/wayland-*; do
        [[ -S $sock ]] && export WAYLAND_DISPLAY="${sock##*/}" && break 2
    done
    sleep .1
done
: "${WAYLAND_DISPLAY:?GNOME did not start}"
dbus-update-activation-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
sleep 2
exec python3 -uB "$here/gnome.py" _session "$shell" "$2"
