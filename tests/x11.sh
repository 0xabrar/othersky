#!/bin/bash
# Every check that a script can do: the code, each part on a private desktop, and the whole debug app.
set -euo pipefail
cd "$(dirname "$0")/.."
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XAUTHORITY DBUS_SESSION_BUS_ADDRESS
export CARGO_HOME=${CARGO_HOME:-"$HOME/.cargo"} RUSTUP_HOME=${RUSTUP_HOME:-"$HOME/.rustup"}
home=$(mktemp -d /tmp/task.XXXXXXXX)
export HOME=$home XDG_SESSION_TYPE=x11 XDG_RUNTIME_DIR=$home CODEX_HOME=$home/code
export XDG_CONFIG_HOME=$home/config XDG_CACHE_HOME=$home/cache XDG_DATA_HOME=$home/data XDG_STATE_HOME=$home/state
export PULSE_SERVER="unix:$home/unused" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
unset XDG_CURRENT_DESKTOP OTHERSKY_PRETEND SCENE
nice -n 5 cargo test --locked --offline --release -j 4 --workspace
private() {
    local runner=$1
    shift
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="bash $PWD/$runner" \
        nice -n 5 cargo test --locked --offline --release -j 4 "$@" -- --ignored --nocapture
}
private crates/hands/tests/private-x.sh -p othersky-hands --test x11
private crates/shortcuts/tests/private.sh -p othersky-shortcuts --test x11
private crates/hands/tests/places.sh -p othersky --bin othersky
private crates/senses/tests/private.sh -p othersky-senses --test private
private crates/portal/tests/private.sh -p othersky-portal --test private
# Needs libglib2.0-bin and gnome-settings-daemon-common.
private crates/shortcuts/tests/gsettings.sh -p othersky-shortcuts --lib
crates/pretend/test.sh
bash crates/engine/tests/private.sh
tests/app/run.sh
