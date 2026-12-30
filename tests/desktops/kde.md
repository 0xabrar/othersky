# KDE Plasma on Wayland

Use a disposable Debian 13 VM, a test user with sudo, no physical microphone, and a text console. Tested with KWin 6.3.6, KDE portal 6.3.5 and PipeWire 1.4.2. Use a virtio GPU with a primary DRM device accessible to the test user (group video). KWin runs its virtual backend at 1280×720 with software rendering. The panel and launcher are optional.

From the repository root:

```sh
k() { bash tests/desktops/kde.sh "$@"; }
k setup                   # shared VM provisioning plus Plasma tools and a debug build
# Reboot the disposable VM after first-time provisioning, as setup.sh requests.
k start                   # or k start 2 for two outputs. Prints the new home.
k shot /tmp/off.png
k click 640 30            # sign in to the local fixture
k click 640 124           # the test xdg-open handles this
sleep 2
k click 640 30            # turn on
sleep 2
k shot /tmp/permission.png
k human 640 457           # Share. Refuse at 736 457. Check which output has the dialog.
k seen | tail
# Wait for open. Give each picture a fresh absolute path.
printf '%s\n' '[{"picture":"/tmp/first.ppm"}]' > /tmp/steps.json
k skydive /tmp/steps.json
k seen | tail
k stop
```

Each command runs outside the private desktop. Use absolute file paths. The printed home contains session.log, events and peer. Use `everyday.py` to generate JSON arrays. Split them at gates for pictures. Gates don’t pause. After a refusal or timeout, type a new request before testing more actions. Hover by moving to (640,30) for half a second. Use `k right 640 30` for Quit. Keys use Linux names, e.g. `k key leftctrl+enter`, `k hold leftctrl+leftalt+a 2`. Type supports printable US keys. A drag takes an optional fifth argument in ms per step. `k human X Y` uses the same independent KWin input as `click`. Use `k takeover` for relative motion during a stroke.

`k run kate -n &` and `k run kolourpaint &` launch native apps. Use `k place org.kde.kate 0 80 640 610` and `k place org.kde.kolourpaint 640 80 640 610` to tile them. Konsole's class is org.kde.konsole. Allow half a second for focus. Paste into the visible canvas with Ctrl+V. Inkscape's palette and welcome dialog vary by version. Inspect the actual targets.

`k lock` uses Meta+L. For the menu start `k run plasmashell --no-respawn &`, then open the launcher, Leave, Lock. For idle use Plasma's Screen Locking timeout. Pipe the disposable VM user's test-only unlock string on stdin to `k unlock` while the greeter is active. Never use real credentials. A chroot without logind cannot suspend or test a full display-manager login. Startup uses the installed autostart entry. Plasma has no Add button. Meta+D is taken by KWin.

Select Virtual-1 in What it sees for shared-output removal. `k unplug` disables output 2, `k plug` restores it on the right. Leave Virtual-0 selected to remove the unshared screen. Try `k run kscreen-doctor output.1.scale.1.5`. Use decoded frame dimensions for the grid. Space changes by more than six seconds to avoid the rapid-change stop. Try `k run kscreen-doctor output.1.rotation.left output.2.position.720,0` with two outputs. KWin 6.3.6 virtual can send black video on a single rotated output. Check the decoded frame since KWin’s own screenshot can stretch portrait.
