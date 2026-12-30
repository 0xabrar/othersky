#!/bin/bash
# Is the X11 test session worth using? Changes nothing.
set -u
cd "$(dirname "$0")/../../.."
bad=0
ok() { echo "ok    $*"; }
no() { echo "WRONG $*"; bad=1; }

if systemd-detect-virt --quiet --vm; then ok "a virtual machine"; else no "this is not a virtual machine, so stop here"; fi
if compgen -G '/dev/snd/pcm*' >/dev/null; then no "it has sound hardware"; else ok "no sound hardware"; fi

app=target/debug/othersky
for bin in "$app" target/debug/othersky-pretend; do
    if [[ ! -x $bin ]]; then
        no "$bin is not built"
    elif [[ -n $(find src crates Cargo.toml Cargo.lock -type f \
        \( -name '*.rs' -o -name '*.toml' -o -name '*.lock' -o -name '*.wgsl' \) -newer "$bin" -print -quit) ]]; then
        no "$bin is older than the code, so build again"
    else
        ok "$bin is newer than the code"
    fi
done

state=/run/othersky-x11
if [[ ! -f $state ]]; then
    no "no session. Run: sudo tests/desktops/x11.sh start"
    exit 1
fi
home=$(<"$state")
if [[ ! -O $home ]]; then
    no "the session in $home is someone else's"
    exit 1
fi
ok "your session in $home"
if [[ -S /tmp/.X11-unix/X87 && -e $home/ready ]]; then ok "the desktop is up"; else no "the desktop is not up. See $home/session.log"; fi
installed=$home/.local/share/othersky/bin/othersky
if cmp -s "$app" "$installed"; then ok "it runs this build"; else no "it runs another build, so stop it and start again"; fi
if pgrep -u "$UID" -f "^$installed" >/dev/null; then ok "othersky is running"; else no "othersky is not running"; fi
if [[ $(head -1 "$home/live" 2>/dev/null) == OTHERSKY_PRETEND=http://127.0.0.1:* ]]; then
    ok "Skydive is the pretend one"
else
    no "the pretend Skydive did not start, so stop here"
    exit 1
fi
opens=$(grep -c '"event":"open"' "$home/live")
ends=$(grep -c '"event":"end"' "$home/live")
if ((opens > ends)); then echo "      Skydive is on"; else echo "      Skydive is off"; fi
exit $bad
