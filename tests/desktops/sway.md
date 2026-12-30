# Sway

Use a disposable Debian 13 VM with a text console and no audio devices.
Tested on Sway 1.10.1 with its stock config, headless outputs and Pixman.
On the VM, as the test user with sudo, run from the checkout:

```sh
tests/desktops/sway.sh setup
# Power off, disconnect sound devices and boot again. Log in at the console.
cargo build --locked -p othersky -p othersky-pretend
s=tests/desktops/sway.sh
$s start
d=$($s home)
$s shot "$d/start.png"
```

Follow the [scenarios](README.md). The driver installs into a private home,
starts a local pretend peer and opens a 1280×720 grid. On first use, click
the sky and follow the sign-in notice. The test opener handles it locally.
Check `$d/peer.log` for a new open event before sending a scene. Use
`$s run swaymsg -t get_tree` for window IDs and `$s run foot` for a terminal.
Use `$s run swaymsg '[con_id=ID] floating enable'` for a movable title bar.
Check the actual palette and handle positions in Inkscape before dragging.

- Sway has no sharing dialog (6), lock menu or default lock shortcut.
  Use `$s lock` and `$s unlock` (swaylock and SIGUSR1). For a shortcut,
  run `$s run swaymsg "bindsym Ctrl+Alt+l exec swaylock -c 345678"`,
  then `$s key ctrl+alt+l`. For idle, run `$s run swayidle timeout 5 'swaylock -c 345678'`
  and stop that timer before unlocking. For these external lockers send
  SIGUSR1 to the test swaylock parent PID. Real suspend needs a VM with logind.
- `$s plug` adds HEADLESS-2 on the right. Launch
  `$s run python3 tests/desktops/window.py org.othersky.Dual` after plugging
  for different markers. Select only the second screen in What it sees.
  `$s unplug` disables it. Use `$s run swaymsg output HEADLESS-1 scale 1.5`
  or `transform 90` for the grid. Restore scale 1 and transform normal.
- Sway 1.10.1 never reports cursor positions here. On 1.12 they can arrive
  late. Check target events, not just the cursor. Use `human` and `takeover`
  with the named test mouse. In a chroot set TEST_UINPUT to its device node.
- Add in Account updates the private copy of the Sway config. Check it
  before and after removing shortcuts. Run `$s stop` when finished.
