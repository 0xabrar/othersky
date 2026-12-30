#!/bin/sh
# Keep Cargo's toolchain and offline cache, isolate all application state.
set -eu
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
scratch=$(mktemp -d /tmp/othersky-pretend.XXXXXXXX)
export HOME="$scratch"
trap 'rm -r -- "${scratch:?}"' EXIT
export CODEX_HOME="$HOME/codex" XDG_RUNTIME_DIR="$HOME/run" XDG_CONFIG_HOME="$HOME/config"
export XDG_DATA_HOME="$HOME/data" XDG_STATE_HOME="$HOME/state" XDG_CACHE_HOME="$HOME/cache"
mkdir -m 700 "$XDG_RUNTIME_DIR"
unset DISPLAY XAUTHORITY DBUS_SESSION_BUS_ADDRESS
dbus-run-session -- cargo test --offline -j 2 -p othersky-pretend
