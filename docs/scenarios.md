# Desktop test results

We tested Othersky on X11, GNOME, KDE Plasma, Sway, Hyprland and Niri. All six placed nine clicks within one pixel of their targets, typed into another app and displayed a note.

## How to run the tests

[Desktop test plan](../tests/desktops/README.md) · [Everyday checks](../tests/desktops/EVERYDAY.md) · [Whole app on X11](../tests/app/README.md)

## Results by area

In v0.1.0, all 25 [account tests](../tests/desktops/README.md#sign-in-and-account-changes) and 41 [X11 app scenarios](../tests/app/README.md) passed. We signed out, signed back in and started sharing without restarting Othersky.

The automated checks used a [local stand-in for Skydive](../crates/pretend/src/main.rs).

| Area | What we verified |
|---|---|
| [Screen privacy](#screen-privacy) | Sharing stopped when the selected display disconnected on all six desktops. Reconnecting it left the new selection intact. |
| [Permission dialogs](#permission-dialogs) | GNOME and Plasma waited for approval. On Plasma, remote input could dismiss another app’s sharing prompt. |
| [Settings and reconnects](#settings-and-reconnects) | All six used the last Thinking choice. Stop or lock cancelled a pending restart. |
| [Network interruptions](#network-interruptions) | X11 recovered automatically after 3 seconds offline. After 20 or 90 seconds, sharing needed a click to restart. |
| [Desktop services](#desktop-services) | Sharing survived a Plasma Shell restart. Restarting the KDE sharing service or PipeWire ended it. |
| [Long sessions](#long-sessions) | In eight hours on X11, all 225 clicks landed exactly once. No crashes or unexpected stops. |
| [System integration](#system-integration) | GNOME stopped sharing on sleep and user switch. Niri stopped before sleep but returned a black picture after waking. |
| [Audio recovery](#audio-recovery) | All six detected the microphone’s return. X11 and Plasma also switched to a spare microphone when the selected one disappeared. |

[Desktop comparison](#desktop-comparison) · [Terminal protection](#terminal-protection) · [How we check a click](#how-we-check-a-click)

## Screen privacy

| Desktop | Result |
|---|---|
| All six | Notes disappeared when we switched displays. During the shared-display unplug checks we saw no frames from the other screen. |
| Plasma | The selected region of the combined desktop matched the chosen display. At mixed scales, all 36 unobstructed clicks landed within one logical pixel. A first click near a corner could miss when the pointer started on a different display. |
| GNOME 46 | With two displays reporting the same serial number, Othersky rejected the wrong restored display and reopened the picker on all three restarts. |
| Sway | All 36 clicks on mixed-scale layouts landed within one logical pixel at 125% and 175% beside a 100% display. |
| Niri | On three displays, all 15 clicks at the centres and inset corners landed on the selected display within one pixel. |

## Permission dialogs

- **GNOME and Plasma** waited for permission before sharing. Cancelling left sharing off. One click reopened the picker. Valid remembered access let settings stay open.
- **Plasma** showed another app’s screen-sharing prompt in the shared picture. Remote input could change focus and dismiss the prompt. Whether it could approve access remains unverified. We did not test password prompts.
- **Plasma** delivered clicks to a notification or launcher covering the intended target. The application underneath received no click.

## Settings and reconnects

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
| Plan mode waits for settings to close | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Changes while off wait for the next start | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Reconnect a missing microphone | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |

On GNOME, a settings restart interrupted typing, dismissed a pending question without answering it and preserved mute. On Plasma, Back and Close each saved once. Clicking outside the card left the draft open and unsaved.

## Network interruptions

We interrupted an isolated X11 connection. Each condition was tested once.

| Condition | Result |
|---|---|
| Offline for 3 seconds | The same session resumed. The waiting click landed exactly once. |
| Offline for 20 or 90 seconds | Sharing stopped. One click started a new session with working sound, picture and input. |
| UDP blocked | The connection used TCP. Video, sound and a click reached their targets. |
| A sign-in page replaced the server response | Othersky offered a retry. It connected once the page cleared. |
| 400 ms round trip and 5% packet loss | Sound and two commands arrived. The test receiver could not decode video, so picture recovery is unverified. |

The local setup could not reproduce a DNS timeout or a change of network address.

## Desktop services

| KDE Plasma event | Result |
|---|---|
| End sharing in the desktop indicator | Sound and video stopped. A retry worked. |
| Restart Plasma Shell or the portal front end | The same session kept sending pictures and accepting clicks. |
| Restart the KDE portal backend | Sharing stopped. One retry restored it. |
| Restart PipeWire | Sharing stopped. A retry took about 65 seconds to restore media in one run. |
| Stop KWin | The desktop and Othersky exited. A new desktop session worked. |
| Start a second recorder before or during sharing | Both applications received video at the same time. |

## Long sessions

An Xfce process ran for eight hours on a software-rendered VM. It spent 7½ hours sharing and 30 minutes off.

- All **225 of 225** scheduled clicks reached the requested point exactly once across nine targets.
- Two starts and stops, eight settings visits and seven cloud moves completed without a hang, crash or unexpected connection.
- Across 97 samples, file and thread counts showed no sustained growth. Memory apportioned across the app and its helper processes rose 9.7 MiB from first to last sample.

## System integration

| Environment | Result |
|---|---|
| GNOME and Niri | Both released held input and stopped media before sleep in three trials each. GNOME resumed off and restarted with one click. Niri reopened with a black picture, also visible in an independent screenshot. |
| GNOME | Switching users stopped sharing. The second user had no cloud from the first account. Returning left sharing off. |
| Sway | Separate users ran independent sessions. A second login under the same user could route a toggle to the existing desktop. |
| Sway | Without usable Vulkan, startup reported an error and sent no media. Full or read-only home directories produced an error and the app exited. |
| Sway | A game holding the pointer intercepted the Stop click. The keyboard shortcut still stopped sharing. Killing the app during a drag could leave clicks routed to the original window until it closed. |
| Ubuntu, Debian, Fedora and Arch | The native packages installed and opened the demo. Upgrade tests with APT, DNF and pacman preserved a saved preference. The Ubuntu per-user archive installed without Cargo. |

## Audio recovery

| Environment | Result |
|---|---|
| All six | Removing the last microphone showed the missing-microphone state. Adding it back restored Listening. |
| X11 | Capture and playback switched to the remaining devices without ending the session. Restarting the private PulseAudio server restored sound on the same connection. |
| Plasma | Removing the selected headset moved capture to the default input and kept the saved preference. The device list updated while open. |

The tests used virtual audio devices. They verified routing and packet delivery. Speech quality was outside the test.

## Desktop comparison

✅ Passed · 🟡 Partial · ❌ Failed or unsupported · **?** Unverified · **—** Does not apply

### Starting and sharing

| Scenario | X11 | GNOME | Plasma | Sway | Hyprland | Niri |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| Start with sharing off | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Sign in and start sharing | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Stop during an action | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Quit and check the process exits | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Start once at login | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ |
| Decline sharing and try again | — | ✅ | ✅ | — | — | — |

Plasma’s startup entry launched one instance. A full login through its display manager remains unverified.

### Drawing and input

| Scenario | X11 | GNOME | Plasma | Sway | Hyprland | Niri |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| Draw a continuous stroke | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Draw, move and resize a shape | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Select, replace, scroll and drag | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Switch between two apps | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Move and resize a window | ✅ | 🟡 | ✅ | ✅ | ✅ | ✅ |
| Drag across the cloud | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Take over the mouse mid-stroke | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ |

On GNOME, window movement worked. Automated edge resizing remains unverified. On X11, an abrupt pointer jump could leave a short tail on a stroke.

### Controls and privacy

| Scenario | X11 | GNOME | Plasma | Sway | Hyprland | Niri |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| Only the person can answer a question | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Mute and unmute | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Type a request without losing letters | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Move the cloud and keep its position | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ |
| Change every setting and reopen | ✅ | 🟡 | 🟡 | 🟡 | 🟡 | 🟡 |
| Show consecutive messages and questions | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Protect personal pages and text entry | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Block input to terminal windows | ✅ | ❌ | ✅ | ✅ | ✅ | 🟡 |
| Protect the Add shortcut button | — | — | — | ✅ | ✅ | ✅ |

On Plasma, note placement at the edge remains unverified. Only X11 covered every settings control. See [terminal protection](#terminal-protection) for input restrictions.

### Locking and displays

| Scenario | X11 | GNOME | Plasma | Sway | Hyprland | Niri |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| Lock during a drag | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ |
| Unlock and restart three times | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Lock with a question or settings open | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Suspend and resume the machine | ? | ✅ | ? | ? | ? | 🟡 |
| Stay on during ordinary screen changes | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Disconnect the shared display | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Reconnect the display | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Disconnect a different display | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ |
| Scale and rotate the display | 🟡 | ✅ | 🟡 | ✅ | ✅ | 🟡 |

A held drag could delay locking on X11. On Plasma, two display changes within five seconds could stop sharing, and a single rotated display produced a black picture. Rotation remains unverified on X11 and Niri.

### Shortcuts

| Scenario | X11 | GNOME | Plasma | Sway | Hyprland | Niri |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| Set a shortcut and hold it | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Detect a shortcut conflict | ✅ | ? | ✅ | ? | ✅ | ✅ |
| Remove a shortcut and restore the binding | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Use launcher, workspace and Shift shortcuts | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |

GNOME and Sway intercepted conflicting shortcuts before the recorder received them. The previous binding still worked.

## Terminal protection

A check means the terminal refused the action. A cross means the action reached the terminal.

| Action blocked | X11 | GNOME | Plasma | Sway | Hyprland | Niri |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| Typing | ✅ | ❌ | ✅ | ✅ | ✅ | ✅ |
| Clicks | ✅ | ❌ | ✅ | ✅ | ✅ | 🟡 |
| Scrolling | ✅ | ❌ | ✅ | ✅ | ✅ | 🟡 |

- GNOME Wayland lacks the window information needed to block terminal input.
- Niri blocks typing in tiled and floating terminals. It blocks clicks and scrolling only in floating terminals.
- X11 blocked typing, clicks and scrolling in the dedicated input test.
- Terminals embedded in other applications, including code editors, can go undetected on all six desktops.

## How we check a click

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="images/test-dark.svg">
    <img src="images/test-light.svg" width="660" alt="A test script requests a click. A separate window records where it landed so we can compare the coordinates.">
  </picture>
</p>

The test window records the coordinates it received. We compare each press with the intended point after scaling the shared picture to the display.
