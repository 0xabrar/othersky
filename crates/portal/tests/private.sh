#!/bin/sh
# Pass the compiled private.rs test executable as the first argument.
set -eu
dir=$(mktemp -d /tmp/task.XXXXXXXX)
mkdir -m700 "$dir/run" "$dir/state" "$dir/state/othersky"
for mode in refuse view drawn gone other same; do
    case $mode in
    gone | other) screen="0 0 640 480" ;;
    same) screen="-640 0 640 480" ;;
    *) screen= ;;
    esac
    [ -z "$screen" ] || (umask 077 && printf '%s\nstale' "$screen" >"$dir/state/othersky/portal-single")
    env -i PATH=/usr/bin:/bin HOME="$dir" XDG_RUNTIME_DIR="$dir/run" XDG_STATE_HOME="$dir/state" OTHERSKY_FAKE_PORTAL="$mode" \
        dbus-run-session -- /usr/bin/python3 "$(dirname "$0")/portal.py" "$1"
done
rm -r -- "${dir:?}"
