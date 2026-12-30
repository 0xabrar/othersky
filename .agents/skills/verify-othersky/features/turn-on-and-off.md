# Turn it on and off

The sky is always there. Click the cloud to start Skydive and the square to stop it. While it's off, nothing leaves the computer.

## Sub-features

- `on` starts a session, and Skydive gets the screen and the microphone.
- `off` ends it at once. No more pictures or sound go out.
- `again` starts a new session that knows nothing about the last one.
- `quit` closes the app.

## How to get to it (user POV)

- Click the sky to turn it on.
- Point at the sky and click the square stop button below it. Clicking the blue sky opens the typing box.
- Use the shortcut, if one is set. See [Shortcuts](shortcuts.md).
- Right-click the sky and choose "Quit Othersky".

## Driving it with x11.sh

Preconditions: a fresh session from Launch, stopped just before its last click, so signed in and still off.

- **Off.** `x11 shot "$proof/off.png"`. The sky is dark with a cloud, and `grep -c '"event":"frame"' "$home/live"` is 0.
- **On.** `x11 click 960 32`. A line with `open` appears in `$home/live`, then `frame` and `sound`. `x11 move 960 700` and `x11 shot "$proof/on.png"`: the sky is blue and says "Listening".
- **What Skydive sees.** `x11 picture "$home/first.ppm"`. Wait for the file, then copy it to `"$proof/"`. It shows the same screen as `on.png`.
- **Off again.** `x11 move 960 32`, then take a picture. Click the square at (1048, 81) beside Listening. If the typing box is open, the square is farther right. A line with `end` appears. Its `last_frame` and `last_sound` are no later than about a second after the click, and no `frame` follows.
- **Again.** `x11 click 960 32`. A second `open` appears.
- **Quit.** `x11 click 960 32 right`, `x11 shot "$proof/menu.png"`, then click the entry you see. The sky is gone, and `"$skill/doctor.sh"` says that othersky isn't running. Run `"$skill/proof.py" "$home" "$proof"` to save the logs. Expect two sessions and NOTHING CHECKED.

## Gotchas

- The first click on a fresh home asks for the sign-in. It doesn't start anything.
- A click right after a move can hide a bug. `x11 click` already rests for a second first.
- After quitting, start a new session for the next page.
