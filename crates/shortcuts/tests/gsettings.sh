#!/bin/bash
# From the workspace root on x86_64 Linux, with libglib2.0-bin and gnome-settings-daemon-common installed:
# CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="bash $PWD/crates/shortcuts/tests/gsettings.sh" cargo test -p othersky-shortcuts --lib
# The real gsettings with a settings file of its own, so no desktop's settings are read or changed.
set -eu
home=$(mktemp -d /tmp/task.XXXXXXXX)
env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$home" XDG_CONFIG_HOME="$home/config" XDG_RUNTIME_DIR="$home" \
    GSETTINGS_BACKEND=keyfile GSETTINGS_SCHEMA_DIR="${GSETTINGS_SCHEMA_DIR-}" "$1" --ignored --exact gnome::tests::the_real_gsettings_does_the_same --nocapture
