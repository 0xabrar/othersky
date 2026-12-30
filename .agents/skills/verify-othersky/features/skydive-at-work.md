# Skydive uses your apps

Skydive moves the mouse, clicks, types and draws in the apps on the screen, exactly where it means to. The person's own mouse comes first.

## Sub-features

- `click` lands where Skydive pointed.
- `type` arrives whole and once in the app in front.
- `note` shows an answer on top of the screen.
- `takeover` stops a stroke when the person moves the mouse.

## How to get to it (user POV)

- Turn the sky on and ask for something.
- Move your own mouse while Skydive works, to take over.

## Driving it with x11.sh

Preconditions: on, with only the test window behind it.

- **Click the grid.** Write `$proof/grid.json` with one click for each of the nine yellow squares, x = 192, 640, 1088 and y = 216, 396, 576, and the text `"grid"` at the end:

  ```sh
  python3 -c 'import json; print(json.dumps([dict(id=f"{x},{y}", ok=True, command=dict(type="computer.click", x=x, y=y)) for y in (216, 396, 576) for x in (192, 640, 1088)] + ["grid"]))' >"$proof/grid.json"
  x11 skydive "$proof/grid.json"
  until grep -q '"name":"grid"' "$home/live"; do sleep .1; done
  ```

  In `$home/events`, each `button` with `"down": true` is within one pixel of 1.5 times its point.
- **Type.** `x11 launch mousepad`, wait until its window is there, and look where its page is. Send a click on the page, then `{"id": "text", "ok": true, "command": {"type": "computer.text", "text": "Hello from Skydive"}}`. `x11 shot "$proof/typed.png"` shows the whole text once.
- **Draw a note.** Send `{"id": "note", "ok": true, "command": {"type": "computer.ink", "tool": "text1", "points": ["400,300"], "text": "Look here"}}`. `x11 shot "$proof/note.png"` shows it near (600, 450).
- **Take over.** Run `"$skill/proof.py" "$home" "$proof"` first. Start a new session, so that the test window is in front. Send the `interrupt` scene, and run `x11 takeover` as soon as the button is down. The stroke ends there, and in `$home/events` the button is up. Skydive goes on after 1.5 seconds of stillness.
- **Proof.** `"$skill/proof.py" "$home" "$proof"` prints the checks. Only the commands that `takeover` cut short may be wrong.

## Gotchas

- `ok` in a result only means that the command was carried out. The events of the test window say where it landed.
- mousepad covers the test window, so do the grid first.
- Real drawing apps are in scenarios 7 to 10 of the [desktop guide](../../../../tests/desktops/README.md#skydive-at-work).
- Skydive's commands in a terminal are refused. That's on purpose.
