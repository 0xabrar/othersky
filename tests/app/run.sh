#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --locked --offline -j 3 -p othersky -p othersky-pretend
bin=$(realpath "${CARGO_TARGET_DIR:-target}/debug")
read -ra standard <<<"$("$bin/othersky-pretend" list)"
extra=(mouse about settings entry change interrupt used kill stop-{connecting,listening,working,checking,question})
if (($# == 0)); then
    set -- profile silence
    for scene in "${standard[@]}"; do
        [[ $scene == silence ]] || set -- "$@" "$scene"
    done
    set -- "$@" "${extra[@]}"
fi
export PROFILE_TARGET=${PROFILE_TARGET:-"$PWD/target/app-profile"}
for scene; do
    [[ $scene =~ ^[a-z-]+$ ]] && [[ " ${standard[*]} ${extra[*]} profile " == *" $scene "* ]] || {
        echo "Unknown scene" >&2; exit 2
    }
    if [[ $scene == profile ]]; then
        bash tests/app/profile.sh
    fi
done
out=$(mktemp -d /tmp/othersky-app.XXXXXXXX)
echo "Screenshots in $out"
cache=${APP_CACHE:-$(mktemp -d /tmp/othersky-cache.XXXXXXXX)}
run() {
    local scene=$1 home seconds=100
    home=$(mktemp -d /tmp/othersky-home.XXXXXXXX)
    mkdir "$out/$scene" || return 1
    [[ $scene == profile ]] && seconds=230
    timeout "$seconds" env -i PATH="$PWD/tests/app:/usr/bin:/bin" LANG=C.UTF-8 HOME="$home" CODEX_HOME="$home/code" \
        XDG_CONFIG_HOME="$home/.config" XDG_DATA_HOME="$home/data" XDG_CACHE_HOME="$cache" \
        XDG_RUNTIME_DIR="$home" XDG_STATE_HOME="$home/state" XDG_SESSION_TYPE=x11 \
        PULSE_SERVER="unix:$home/socket" LP_NUM_THREADS=2 OMP_THREAD_LIMIT=1 \
        PROFILE_TARGET="$PROFILE_TARGET" VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
        dbus-run-session -- xvfb-run -a -n "$((200+RANDOM%7000))" \
        -s '-screen 0 960x600x24 -noreset -nolisten tcp' \
        bash tests/app/desktop.sh "$scene" "$bin" "$out/$scene" 2>/dev/null || {
        echo "$scene FAILED"; return 1
    }
    echo "$scene passed"
}
export -f run
export out bin cache
printf "%s\n" "$@" | xargs -P "${APP_JOBS:-3}" -n1 bash -c 'run "$1"' _
