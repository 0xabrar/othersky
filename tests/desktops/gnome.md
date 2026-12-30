# GNOME Wayland

Tested on Debian 13.8 amd64 with GNOME Shell and Mutter 48.7, Xwayland 24.1.6,
GNOME portal 48.0 and PipeWire 1.4.2. Use a disposable VM with uinput, udev,
sudo and current stable Rust. From a text console as a regular user, in the
checkout, with no other desktop running:

```sh
g() { tests/desktops/gnome.sh "$@"; }
g setup                    # log back in if it added you to input
g start                    # prints the temporary home containing log
g shot /tmp/off.png
g launch --toggle          # or hover with g move 640 30, then g human 686 77
sleep 5
g human 640 125            # sign in through tests/app/xdg-open, loopback only
sleep 3
g launch --toggle
sleep 4
g shot /tmp/share.png
```

Look at the picker. Enable remote interaction (894 284), select a screen
if offered (510 483 or 807 483), then Share (920 148). Use `g click X Y`.
Wait for `open` and a frame in `g seen`. Use `g picture /tmp/new.ppm` for
a decoded peer picture, a fresh name each time. Follow the [scenarios](README.md).
Use `g app inkscape`, `g app gnome-text-editor` and `g app foot cat`.
`g right X Y` opens the menu. `g launch` starts another installed copy.
**Run `g stop` before each new start**, including after a failed start.
It removes this session's home, logs and pictures stored there.

- Coordinates are logical pixels. Use `start two` for 1280×720 and 1024×768
  to its right. Add 1280 to x on the right and use `shot FILE 1` there.
  `unplug` removes the right screen and `plug` recreates it. Share only one
  at a time in GNOME's picker. `start 1.5` and `start 2` keep 1280×720 logical.
  `start 90` gives 720×1280. Recenter the clicks for portrait.
- `drag X Y X Y [ms]` takes an optional duration. Use `key ctrl+alt+a`,
  `hold ctrl+alt+a 2` and `type` with simple US text. Headless Mutter takes
  input on its remote devices. For `human` and `takeover` the debug build
  also sees a separate evdev test mouse. Setup gives the VM test user
  input access and a private uinput node. Never do this on a personal machine.
- Shell, Xwayland, portals, screen shield and PipeWire run in a private
  session with silent audio. `lock` sends Super+L. For the menu, leave
  fullscreen and press Super+S. `unlock` signals the shield without a password.
  Private substitutes for GDM, logind and SessionManager supply the session,
  `idle` (presence change) and `sleep on` / `sleep off` (PrepareForSleep).
  This doesn't test GDM login, a real idle timer or physical suspend.
  Scenario 22 doesn't apply. GNOME 48 uses the portal for shortcuts, with no
  compositor config file to compare. GNOME 46 keeps them in its settings. There
  compare `dconf dump /org/gnome/settings-daemon/plugins/media-keys/` before
  Add and after both are cleared, with a custom shortcut of your own in it.
