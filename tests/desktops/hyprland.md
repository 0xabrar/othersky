# Hyprland in a disposable VM

Tested on Debian sid, Hyprland 0.57.2 with the packaged Lua configuration,
Hyprlock, GTK 4, Inkscape 1.4.3, Drawing 1.0.2, Mousepad 0.7.1 and foot
1.29. Use a fresh text console VM without sound devices, real accounts or
shared user data. Setup grants input access. Reboot after setup.

```sh
d=tests/desktops/hyprland.sh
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

Virtual-1 is 1280×720. The driver keeps a virtual mouse and keyboard
attached. Use `human X Y` for a trusted click and `right X Y` for Quit.
Split interrupt at the takeover gate. Run `takeover`, then send the pause
and move. Gates only log their names. After a denial, type a new request
into the sky before sending more commands.

Use `lock` and `unlock` for Hyprlock. There is no lock menu, idle policy,
suspend or permission prompt here. `plug` adds Night at (1280,0). Restart
the GTK target after plugging in to paint both grids, using
`"$d" run python3 tests/desktops/window.py org.othersky.Target &`. Choose Night in
What it sees and drag the sky there before `unplug`. Look at the right
edge of Virtual-1 for the fallback sky. Check `run hyprctl -j monitors`.
For 150% use `run hyprctl eval 'hl.monitor({output="Virtual-1",mode="1440x900@60",position="0x0",scale=1.5})'`.
1280×720 rounds to 160%. Use scale 1 and transform 1 for 90°.

Close the grid with `kill "$(cat "$h/target.pid")"`. Start apps with
`"$d" run mousepad --disable-server &` and `"$d" run drawing &`. Keep
their PIDs and close them afterwards. Dismiss Drawing's help dialog.
Use `foot cat` to keep input out of a shell. Check geometry with
`run hyprctl -j clients`. Float Drawing with
`run hyprctl dispatch 'hl.dsp.window.float({action="toggle"})'`.
Enable border resizing for the edge test with
`run hyprctl eval 'hl.config({general={resize_on_border=true}})'`.
For the conflict check reserve Ctrl+U using
`run hyprctl eval 'hl.bind("CTRL + U", hl.dsp.exec_cmd("true"))'`.
See [EVERYDAY.md](EVERYDAY.md). On tiled Inkscape the black, clear and red
swatches were at (70,648), (37,648) and (402,635). Verify with a shot first.
Split settings at each gate to let the popovers settle.
