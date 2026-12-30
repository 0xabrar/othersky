# Niri in a disposable VM

Tested on Debian sid, Niri 26.04 nested inside headless Sway 1.12, GTK 4,
Inkscape 1.4.3, Mousepad 0.7.1 and foot 1.29. Use a text-only VM with no
audio hardware or shared user data. Run the setup once, then log back in
after the reboot requested by [setup.sh](setup.sh). It grants access to input
devices. Use Niri 25.08 or newer. If absent, setup builds v26.04.

```sh
d=tests/desktops/niri.sh
"$d" setup
# After reboot, from the repository root
CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked -j4 -p othersky -p othersky-pretend
"$d" start
h=$("$d" home)
"$d" shot "$h/off.png"
"$d" click 640 29
"$d" click 640 124    # local sign-in notice
"$d" click 640 29     # wait for open and frame in seen
python3 tests/desktops/everyday.py settings >"$h/steps.json"
"$d" skydive "$h/steps.json"
"$d" seen
"$d" stop
```

The outer compositor has one undecorated 1280×720 surface at scale 1.
Only shortcut chords such as `key ctrl+g` and `hold ctrl+g 2` use its seat.
Niri bypasses bindings for its own virtual keyboards. Use `type` for text,
`right X Y` for Quit and `human X Y` for trusted presses. `takeover` creates
a test mouse, waits 1.3 s for discovery and moves it. Split interrupt at
the takeover gate before sending the final pause and move.

Use `run niri msg -j windows` to check focus. The GTK target is fullscreen.
Close it with `kill "$(cat "$h/target.pid")"` before opening real apps with
`"$d" run mousepad --disable-server &` or `"$d" run drawing &`. Keep the
PIDs and close those apps when done. Dismiss Drawing's help dialog. Use
Drawing's pencil on the right for split, and Inkscape fullscreen for draw.
See [EVERYDAY.md](EVERYDAY.md) for coordinates. Live gates only log a name.
Send separate JSON arrays for steps you want to inspect. After a denial,
send a new request from the sky before trying further commands.

`lock` starts swaylock and `unlock` signals only that lock. This session has
no lock menu, idle policy, suspend or consent prompt. Plug and unplug are
unavailable because nested Niri exposes one winit output. Test scaling with
`run niri msg output winit scale 1.5` or `2`, then restore `1`. Check
`run niri msg -j outputs` because winit ignores rotation. Only floating
windows report positions, so verify terminal typing with focus and pointer
refusals in floating windows. Use `foot cat` to keep input out of a shell.
