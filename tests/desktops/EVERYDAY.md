# Skydive's scenes

[everyday.py](everyday.py) writes a scene as a JSON array. The desktop's script sends it to the pretend Skydive in the running session:

```sh
python3 tests/desktops/everyday.py draw >/tmp/draw.json
tests/desktops/sway.sh skydive /tmp/draw.json
```

In the array, a text is a gate, a number is a pause in milliseconds, and an object is one command with the result to expect. A gate only prints its name and doesn't wait. To look at the screen there, split the array and send the parts one by one.

The positions belong to a picture of 1280×720, with the sky at the top centre and fresh settings.

On X11 the test desktop is larger, 1920×1080, so othersky's own windows are smaller in that picture. For `settings`, `question` and `personal` use the scripts of the [verify-othersky](../../.agents/skills/verify-othersky/SKILL.md) skill there.

| Scene | Set it up | Then look at |
|---|---|---|
| `draw` | Inkscape with an empty 1000×500 page, maximised. Nothing between (175,240) and (765,465) | One line, a circle and then a wave, on the points of `stroke()` |
| `rectangle` | Inkscape. Wait at `moved` until the handles are there | Drawn, moved, larger, and its old size again after the undo |
| `long` | Inkscape | A five-second line, then one across the sky |
| `split` | An editor on the left half, a drawing app with its pencil chosen on the right | Text left, a line right, text left again, then the copied text on the right |
| `interrupt` | At `takeover`, use `takeover` while the button is held | The line ends at once. After 1.6 seconds the mouse goes to (740,340) and draws nothing |
| `settings` | othersky is on. Touch nothing | Large text and the fastest mouse, saved |
| `personal`, `account`, `entry` | Open that page yourself and leave it open | Everything is refused and nothing on the page changed |
| `question` | Say no by hand at `deny` | Nothing answered it |

Colours, handles and drawing areas are in another place in each version of an app. Find them in a picture first.
