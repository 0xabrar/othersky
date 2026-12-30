[← Back to othersky](../README.md)

# Scenario tests

All six desktops passed the same click test. A test window recorded nine clicks on a grid. We also checked that a typed sentence reached the target app and that a note appeared above it.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="images/test-dark.svg">
    <img src="images/test-light.svg" width="660" alt="A test script requests a click. A separate window records where it landed so we can compare the coordinates.">
  </picture>
</p>

A [local stand-in for Skydive](../crates/pretend/src/main.rs) sends repeatable requests to the real client. The receiving app tells us where each click landed. This checks how othersky carries out a request. It doesn't test how Skydive decides what to click.

[All 35 scenarios](#all-35-scenarios) · [Terminal protection](#terminal-protection) · [Settings and reconnects](#settings-and-reconnects) · [Run the tests](#run-the-tests)

## Where desktops differ

| Desktop | What to watch for |
|---|---|
| X11 | Moving the mouse stops a drag. A sudden jump across the screen left a short tail on the stroke. |
| GNOME | The desktop chooses the shared screen. It doesn't expose the window information needed to block input to terminals. |
| KDE Plasma | Removing an unshared display reconnects the session. Two changes within five seconds can leave sharing off. |
| Sway | Drawing and moving a shape worked. The test missed the resize handle. |
| Hyprland | A conflicting shortcut produced a warning. The previous shortcut still worked. |
| Niri | Terminal typing is blocked. Clicks and scrolling can still reach a tiled terminal. |

## All 35 scenarios

The numbers follow the [desktop test plan](../tests/desktops/README.md). These results combine several runs and targeted retests. The text logging and settings cleanup came after those runs.

✅ Passed · ❌ Unsupported or failed · 🟡 Partial · **?** Unverified · **—** Does not apply

### Starting and sharing

| Scenario | X11 | GNOME | Plasma | Sway | Hyprland | Niri |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| 1. Start with sharing off | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 2. Sign in and start sharing | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 3. Stop during an action | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 4. Quit and check the process exits | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 5. Start once at login | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ |
| 6. Decline sharing and try again | — | ✅ | ✅ | — | — | — |

**5.** Plasma ran the startup entry once. A second launch left one cloud on screen. We did not test a full login through a display manager.

### Drawing and input

| Scenario | X11 | GNOME | Plasma | Sway | Hyprland | Niri |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| 7. Draw a continuous stroke | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 8. Draw, move and resize a shape | ✅ | ✅ | ✅ | 🟡 | ✅ | ✅ |
| 9. Select, replace, scroll and drag | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 10. Switch between two apps | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 11. Move and resize a window | ✅ | 🟡 | ✅ | ✅ | ✅ | ✅ |
| 12. Drag across the cloud | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 13. Take over the mouse mid-stroke | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ |

- **7.** Continuous drawing failed on GNOME 48 in the first run. It passed on GNOME 46 in a later run.
- **8 and 11.** On Sway the test missed the shape's resize handle. On GNOME a person resized the window after the automated drag failed to do so.
- **13.** On X11 ordinary mouse movement stopped the stroke in place. A rapid jump across the screen left a short tail.

### Controls and privacy

| Scenario | X11 | GNOME | Plasma | Sway | Hyprland | Niri |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| 14. Only the person can answer a question | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 15. Mute and unmute | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 16. Type a request without losing letters | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 17. Move the cloud and keep its position | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ |
| 18. Change every setting and reopen | ✅ | 🟡 | 🟡 | 🟡 | 🟡 | 🟡 |
| 19. Show consecutive messages and questions | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 20. Protect personal pages and text entry | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 21. Block input to terminal windows | 🟡 | ❌ | ✅ | ✅ | ✅ | 🟡 |
| 22. Protect the Add shortcut button | — | — | — | ✅ | ✅ | ✅ |

- **17.** Plasma passed placement in corners and on a second display. We missed the separate check for notes at the edge.
- **18.** We opened every settings page on all six desktops. Only the X11 run covered every control.
- **21.** See [terminal protection](#terminal-protection) for separate typing, click, and scroll results.

### Locking and displays

| Scenario | X11 | GNOME | Plasma | Sway | Hyprland | Niri |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| 23. Lock during a drag | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ |
| 24. Unlock and restart three times | ✅ | 🟡 | ✅ | ✅ | ✅ | ✅ |
| 25. Lock with a question or settings open | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 26. Suspend and resume the machine | ? | ? | ? | ? | ? | ? |
| 27. Stay on during ordinary screen changes | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 28. Disconnect the shared display | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 29. Reconnect the display | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 30. Disconnect a different display | ✅ | ✅ | 🟡 | ✅ | ✅ | ? |
| 31. Scale and rotate the display | 🟡 | ✅ | 🟡 | ✅ | ✅ | 🟡 |

- **23 and 24.** All six stopped sharing on lock and stayed off after unlock. A held mouse button could delay the lock on X11. We did not verify three consecutive cycles on GNOME.
- **26.** X11 and GNOME handled simulated sleep signals. We did not suspend the machines.
- **28 and 29.** Disconnecting the shared display stopped sharing. After we chose another display, reconnecting the first one did not switch the session back. GNOME showed its picker when we restarted.
- **30.** Plasma reconnected after one change. A second change within five seconds left sharing off. We did not verify removal of an unshared display on Niri.
- **31.** Plasma handled a rotated display beside a second one. A single rotated display gave a black picture. X11 and Niri passed scaling, but we could not verify 90° rotation.

### Shortcuts

| Scenario | X11 | GNOME | Plasma | Sway | Hyprland | Niri |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| 32. Set a shortcut and hold it | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 33. Detect a shortcut conflict | ✅ | ? | ✅ | ? | ✅ | ✅ |
| 34. Remove a shortcut and restore the binding | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 35. Use launcher, workspace and Shift shortcuts | ? | ? | ? | ? | ? | ? |

- **33.** GNOME and Sway intercepted the conflicting keys before the recorder saw them. The previous shortcut still worked.
- **35.** The reports do not cover the complete launcher, workspace, and Shift sequence.

## Terminal protection

A check means the terminal refused the action. A cross means the action reached the terminal.

| Action blocked | X11 | GNOME | Plasma | Sway | Hyprland | Niri |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| Typing | ✅ | ❌ | ✅ | ✅ | ✅ | ✅ |
| Clicks | ✅ | ❌ | ✅ | ✅ | ✅ | 🟡 |
| Scrolling | 🟡 | ❌ | ✅ | ✅ | ✅ | 🟡 |

- **GNOME Wayland** doesn't expose enough window information to block these actions.
- **Niri** blocks clicks and scrolling only in floating terminals. Typing is blocked in tiled terminals too.
- **X11** blocked typing and clicks. Scrolling got through in the original run. The [current rule](../crates/hands/src/x11/limits.rs) blocks it. We still need to retest scrolling.
- On **all six desktops**, terminals inside apps such as code editors go undetected. Keep sensitive windows out of the shared screen.

## Settings and reconnects

We delayed the server's reply so we could change a setting again, stop sharing or lock the screen while othersky was reconnecting. We counted new sessions and checked what the server received.

| Check | X11 | GNOME | Plasma | Sway | Hyprland | Niri |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| Rapid Thinking changes use the last choice | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Pause for 10 seconds while writing instructions without sending them | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Done sends the complete instructions once | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Cancel or Escape discards edits | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Larger replies take effect without restarting | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Stop or lock cancels a pending restart | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Retry after a rejected connection | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Settings stay open with remembered permission | — | ✅ | ✅ | — | — | — |
| Quit saves an unfinished draft while on and off | ✅ | ? | ✅ | ✅ | ✅ | ✅ |
| Reconnect a missing microphone | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |

A slow first frame once closed settings on GNOME. With the fix, settings stayed open when permission was still valid. When approval was needed, the picker appeared on both GNOME and Plasma. Cancelling left sharing off.

## Run the tests

- [Whole app on X11](../tests/app/README.md) runs scripted conversations, checks the windows and saves screenshots on failure.
- [Everyday checks](../tests/desktops/EVERYDAY.md) cover common tasks on a desktop.
- [Full desktop plan](../tests/desktops/README.md) lists the setup, exact steps and expected results for each scenario.
