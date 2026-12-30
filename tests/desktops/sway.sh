#!/bin/bash
set -euo pipefail

desktop=sway
package=sway
portal=wlr
extras=(swaybg swayidle)

compositor() {
    mkdir -p .config/sway
    cp /etc/sway/config .config/sway/config
    export WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 WLR_BACKENDS=headless
    launch sway sway
    wait_for compgen -G "$XDG_RUNTIME_DIR/sway-ipc.*.sock" >/dev/null
    local sockets=("$XDG_RUNTIME_DIR"/sway-ipc.*.sock)
    export SWAYSOCK=${sockets[0]}
    wait_for test -S "$XDG_RUNTIME_DIR/wayland-1"
    export WAYLAND_DISPLAY=wayland-1
}

extent() {
    swaymsg -rt get_outputs | jq -r '[.[]|select(.active)|.rect] |
        [(map(.x+.width)|max), (map(.y+.height)|max)] | @tsv'
}

lock() {
    launch lock swaylock -c 345678
}

outputs() {
    if [[ $1 == unplug ]]; then
        swaymsg output HEADLESS-2 disable
    else
        swaymsg output HEADLESS-1 pos 0 0
        if ! swaymsg -rt get_outputs | grep -q HEADLESS-2; then swaymsg create_output; fi
        swaymsg output HEADLESS-2 enable mode 1280x720 pos 1280 0
    fi
}

source "$(dirname "$0")/wlr-session.sh"
