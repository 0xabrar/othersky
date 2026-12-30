# Shortcuts

Keys that turn Skydive on and off, or mute it, from any app. A new install has none until the person picks them.

## Sub-features

- `set` records keys the person presses.
- `use` works while another app is in front.
- `hold` counts once, however long the keys are down.
- `remove` gives the keys back to the other apps.

## How to get to it (user POV)

- Settings, then "Start and stop", then the button next to a shortcut.

## Driving it with x11.sh

Preconditions: signed in and off, with fresh settings.

- **Set.** Point at the cloud, click the sliders (968, 81), then "Start and stop". Click the button of the first shortcut, then `x11 key ctrl+alt+y`. `x11 shot "$proof/set.png"` shows the keys on the page.
- **Use.** Close the settings and click the test window at (960, 800). `x11 key ctrl+alt+y`. An `open` line appears in `$home/live`. Press the keys again, and an `end` line appears.
- **Hold.** `x11 hold ctrl+alt+y 2`. Exactly one more `open` appears.
- **Remove.** Turn it off, click the same shortcut row, press `x11 key backspace`, close the settings and click the test window again. `x11 key ctrl+alt+y` starts nothing. The key `y` appears in `$home/events`, so the app in front got it.
- **Proof.** `"$skill/proof.py" "$home" "$proof"` counts the sessions. This page sends no commands, so it says "NOTHING CHECKED". Your proof is the number of sessions, the events and the pictures.

## Gotchas

- Every desktop hands out shortcuts in its own way. After a change to `crates/shortcuts`, do scenarios 32 to 34 of the [desktop guide](../../../../tests/desktops/README.md#shortcuts) on each desktop it reaches.
- Xfce has keys of its own. If the page says that they're already used, pick others.
