# Settings and reconnects

[Desktop test plan](README.md) · [Screen selection](screens.md) · [X11 settings walkthrough](../../.agents/skills/verify-othersky/features/settings.md)

Use a private desktop and an independent mouse. Begin with sharing on, a working target and a fresh settings file. Save a snapshot of the original values. Count peer `end` and `open` events, successful starts and request attempts separately. For each case record the user action time, old session’s final frame and sound, and the next ready time.

**Fixture requirement.** The stock interactive peer records session events. Controlled delays, a one-shot refusal and inspection of the exact settings sent in an offer require an instrumented local peer. These controls are missing from the standard live interface. If unavailable, verify the observable UI and session counts, and mark the remaining assertions unverified. Never log real instructions or account data.

## Thinking

1. Drag over every level and return to the original before releasing. Expect no restart. Release on another level. Require a single restart and the settings page to stay open when no new grant is required.
2. Click each level separately. Verify the saved level, and the level in the new offer where observable.
3. Delay the next reply by four seconds. Change levels three times before it arrives. Require the final choice to win, with no stale session taking control.
4. Repeat a change during a held stroke, continuous typing, a pending confirmation and mute in separate trials. Verify button and key release, cancellation of pending input, no approval and preserved mute. Record whether independent takeover ended the drag first.
5. Select the current value again. No new session should open.

## Instructions

1. Type half a synthetic sentence. Wait ten seconds. Check the saved file and the session count. Neither should change.
2. Change Appearance while the draft remains open. The appearance persists and the draft remains unsaved.
3. Complete the sentence and press Done. Require one restart with the exact sentence. Closing settings must not restart it again.
4. Repeat with distinct text for Back, close and clicking outside. Verify one save when leaving. If the desktop keeps the card open on an outside click, the draft should remain pending. Quit with a draft while on and off, then inspect it after relaunch.
5. Try Cancel and Escape separately. Both restore the old text and keep the card open. A second Escape closes it.
6. Attempt peer actions on the text, Done and Cancel. Check [private pages](README.md#what-skydive-may-not-touch) and confirm nothing was saved or sent.

## Screens

Run [screen selection and consent](screens.md). Preserve the five distinct observations for a mid-stroke change, rapid changes, old note removal, unplug and restore, and consent. Record the selected output at the receiving end.

## Off and interrupted

1. While off, change Thinking, instructions and display. No connection opens. Verify all selections on the next start. On GNOME, complete the picker when requested.
2. Delay the new reply by four seconds and click Stop during the restart. Wait beyond the delay. The card closes and sharing stays off.
3. Reject one offer, then allow the retry. Expect an off state, no spinner, a retry message and one deliberate click to reconnect with the new setting.
4. Repeat the delay and lock before it ends. Unlock after the delay. Sharing must stay off.

## Controls and layout

1. Change computer sound, input and output devices, read aloud, pointer speed, reply size and quiet time independently. Verify each effect without a new session.
2. Toggle Plan mode during a task. No restart until settings close and work is idle.
3. Confirm a click, typing, a human answer, mute, the shortcut and Stop still work. On tiling desktops type with a message showing and a pending peer click. Check the entire message reached the peer once.
4. Use light and dark appearances at 1093×614, 960×540 and 1920×1080. Position the cloud at top centre, bottom and two corners. Verify that Stop remains visible and receives the click.
