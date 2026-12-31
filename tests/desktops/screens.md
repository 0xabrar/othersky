# Screens and permissions

[Desktop test plan](README.md) · [Nested VM](inner.md) · [Settings](reconnects.md)

## Screen selection

**Setup.** Start GNOME with `g start two`, Plasma with `k start 2`, or use the platform guide to enable a second output. Use [the inner guest](inner.md) for multiple kernel connectors on Niri. Give each display a unique background and large corner labels, with a target that logs local coordinates. Record logical bounds, scale, rotation and peer frame dimensions. Cover both the selected and unselected displays in an independent screenshot.

1. **Verify selection.** Share A, then B, then C where available. At each `open`, wait for a frame. Save a decoded peer picture and the independent screenshot. Check every edge, the centre and all labels. Fail on a marker from another display. On Plasma inspect the crop when the desktop supplies a combined workspace.
2. **Check targeting.** With the pointer starting on another output, click 12 video pixels inside the top-left corner before any centring move. Repeat three fresh starts. Test the other corners and centre, then the nine-point grid. Convert each point using target width divided by decoded width and target height divided by decoded height. Subtract window offsets if the target is not fullscreen. Require exactly one matching press within one logical pixel and none on other displays.
3. **Vary the layout.** Move B left of A, then above it. Test 100% beside 125%, 150% and 175%. Test 200% and 90° rotation alone and with another screen. Repeat selection, first click, drawing, note placement and cloud movement. A moved cloud must not change the shared display.
4. **Switch under load.** Place a note on A, start a held stroke and choose B. Record who released the button and when. Check the old note is gone, the new session has only B, and the first click hits B. Alternate three times quickly. Confirm only the final selection is active. Record late decodes from the old connection separately from wrong images on the new one.
5. **Remove and restore.** Follow [scenarios 28–31](README.md#screens). Disconnect the shared display mid-drag and check the release and media stop within one second. Reconnect once without restarting and once after choosing another display. Remove an unshared display separately. On Plasma test changes more than six seconds apart and two within five seconds.
6. **Restore a selection.** On GNOME use identical monitor identifiers when possible. Remember B and restart the app three times. For each start record the restored geometry, first frame and picker outcome. A mismatched grant must be rejected before a frame is shared. If the VM cannot present identical identifiers, leave that case unverified.

## Permission dialogs

Run on GNOME and KDE Plasma using a disposable home. Use the desktop’s own picker. Supply approval only through independent human input for the test app.

| Action | Observation required |
|---|---|
| Start without saved consent. Leave the picker open for at least ten seconds. | Picker visible above settings. No new media or Listening state before consent. |
| Cancel, then repeat using the window close button. | Sharing stays off. One deliberate retry reopens the picker. |
| Approve a test screen, remember it and change Thinking. | Correct first frame. The settings page stays visible when the grant is valid. |
| Remove the remembered grant in the guest or change the display layout. | A stale choice cannot silently substitute another display. Confirm the new picker is usable. |
| During sharing, ask a second disposable test app to open its own sharing chooser. | Save the peer view. Send Tab and Escape, then repeat with a dismissal click. Record focus and which window received input. Flag any remote interaction separately. Never grant access to this second request or enter credentials. |
| Show a notification over a known target. | Compare the command result with the receiving app’s event log. Report any intercepted click even if the command returned success. |

Attach the two views, target events, display layout, consent state and connection boundaries. A successful command by itself does not establish where input went.
