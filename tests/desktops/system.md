# System integration

[Desktop test plan](README.md) · [Nested guest commands](inner.md) · [Install and upgrade](../../packaging/README.md#before-publishing)

## Suspend, wake and users

Use a complete disposable guest with logind, a login manager and two temporary users. For GNOME and Niri follow the [nested VM guide](inner.md). Use two and three connectors. Start with a known picture and a held stroke. Save a boot log, target events and peer media timestamps. Do not suspend the outer machine.

1. In the guest driver, use `suspend`, check `query-status` and use `wake` if still suspended. Confirm kernel sleep entry and exit and the sleep mode. Record spontaneous wakeups. A simulated PrepareForSleep event only verifies notification handling.
2. Verify the held button came up and sound and picture ended before sleep. On unlock, check that nothing reopens until a trusted click. Require a fresh nonblack picture of the selected display and one correct target click. Repeat three times. If black, compare an independent compositor screenshot before assigning cause.
3. Switch from the active user to the second user during sharing. Check for media cutoff, no inherited app session and no transferred input. Return to the first login and verify Off. Repeat with logout. Test two different users separately from the same user signed in on X11 and Wayland.

## Startup and recovery

Use a fresh guest snapshot per destructive condition. Restrict storage and driver changes to the disposable app process and test home.

| Case | Procedure and observations |
|---|---|
| Early login | Start before the bar, portal and audio server. Start them individually. Check whether one cloud appears, what it reports and whether one click can start sharing. |
| Storage | Use a separate read-only home, then a small test filesystem with no free entries. Verify a visible error and no hidden active session. Never fill the VM root disk. |
| Preferences | Test empty, truncated, older and newer synthetic settings files separately. Record fallback defaults, known preferences and whether unfamiliar fields survive a save. |
| Graphics | In a disposable process without usable Vulkan, try login and an immediate toggle with the idle cloud hidden. Expect a visible error, zero peer events and exit. Restore software Vulkan and confirm the first decoded picture. |
| Interrupted input | Stop only the test app process abruptly during a held Shift-drag, then separately with an open confirmation. Inspect the next click in a different window and type a lowercase letter. Check for a lingering grab, stuck modifiers or an unintended approval. |
| Fullscreen | Compare an ordinary fullscreen app and a pointer-lock test app. Try the visible Stop button and the registered keyboard shortcut separately. Verify media actually ends. |
| Idle | Work for 15 minutes without human input. Record the configured lock timer, whether it fires and the effect on the session. Confirm the timer works while idle. |
| Accessibility | Check large text, high contrast, reduced motion and screen-reader exposure on GNOME. Test Caps Lock, sticky keys where supported and an English input method with mixed-case punctuation. Record exact target text. |

## Release verification

Follow [the install guide](../../docs/agent-install.md) on a clean VM. Use [the package checklist](../../packaging/README.md#before-publishing) for each distribution. Check app search, one off cloud after login, preference survival across upgrade and removal after reboot.

Use the production package for installation and demo checks. Use a separate test build at the same revision for the pretend service. Record the build used for each outcome. Exercise the grid, typed input, a note, an independently answered question, mute, settings changes, display removal, lock, shortcut removal and microphone return. Verify Stop is reachable on a short screen. Save evidence before stopping the guest.
