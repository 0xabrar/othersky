#!/bin/bash
desktop=Hyprland
package=hyprland
portal=hyprland
extras=(hyprlock drawing mpv)
compositor() {
    mkdir -p .config/hypr
    cp /usr/share/hypr/hyprland.lua .config/hypr/
    launch compositor env HYPRLAND_NO_RT=1 Hyprland -c "$HOME/.config/hypr/hyprland.lua"
    wait_for compgen -G "$XDG_RUNTIME_DIR/hypr/*/.socket.sock"
    local sockets=("$XDG_RUNTIME_DIR"/hypr/*)
    export HYPRLAND_INSTANCE_SIGNATURE=${sockets[0]##*/} WAYLAND_DISPLAY=wayland-1
    wait_for hyprctl monitors
    hyprctl eval 'hl.monitor({output="Virtual-1",mode="1280x720@60",position="0x0",scale=1})'
    launch keyboard wtype -s 86400000
    launch pointer python3 "$pointer" 1280 720 park 100 150
    sleep 4  # Let initial monitor configuration and startup notices settle.
}
extent() {
    hyprctl -j monitors | jq -r '
        [ .[] | (if .transform % 2 == 1 then [.height,.width] else [.width,.height] end) as $size |
            [.x + ($size[0]/.scale), .y + ($size[1]/.scale)] ] |
        [ (map(.[0])|max|round), (map(.[1])|max|round) ] | @tsv'
}
lock() {
    printf 'background {\n color = rgba(152440ff)\n}\ninput-field {\n size = 240, 50\n}\nanimations {\n enabled = false\n}\n' >"$HOME/lock.conf"
    launch lock hyprlock --immediate-render --no-fade-in -c "$HOME/lock.conf"
}
outputs() {
    if [[ $1 == unplug ]]; then
        hyprctl output remove Night
    else
        hyprctl output create headless Night
        sleep .5
        hyprctl eval 'hl.monitor({output="Night",mode="1280x720@60",position="1280x0",scale=1})'
    fi
}
source "$(dirname "$0")/wlr-session.sh"
