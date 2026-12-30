# Settings

A small card with everything a person can change. Most changes work at once, and all of them are still there next time.

## Sub-features

- `open` shows the card, and the same button closes it.
- `change` works at once for sound, reply size, mouse speed and the quiet time.
- `restart` makes one new session at once for Thinking, the person's instructions and the screen, while the card stays open and says how far it is. Plan mode waits until the card closes.
- `draft` counts instructions only with Done, or when the person leaves the page or closes the card. Cancel and Escape bring the old text back.
- `keep` saves everything.

## How to get to it (user POV)

- Point at the sky, then click the button with the two sliders in the words under it.
- Skydive can open and change them too, if asked.

## Driving it with x11.sh

Preconditions: on, with fresh settings.

- **Open.** `x11 move 960 32`, then `x11 shot "$proof/buttons.png"`. Click the sliders button (1016, 81). Wait for the card to appear. `x11 shot "$proof/settings.png"` shows the card with six coloured tiles.
- **Close.** Click the same button. The card is gone.
- **Skydive changes them.** Touch nothing, and play the `settings` scene:

  ```sh
  python3 "$skill/settings.py" >"$proof/change.json"
  x11 skydive "$proof/change.json"
  until grep -q '"event":"settings"' "$home/live"; do sleep .2; done
  ```

  The `settings` line has `"matched":true`, and there's still only one `open`: neither change needs a new session.
- **Kept.** `python3 -m json.tool "$home/.config/othersky/settings.json"` shows `replySize` 24 and `mouseSpeed` "fastest". Open the Replies page again, and it shows the large size.
- **Thinking.** Open Thinking. It says "Changing this starts a new conversation." Let the slider go on another level. One more `end` and one more `open` appear, the card stays open and says "Restarting Skydive…" and then "Thinking is set to …", and the sky goes from "Connecting" to "Listening" without "Off". It can be too quick for a picture. Check both lines and say what you saw. Closing the card starts nothing more.
- **Instructions.** Open Personal, type a sentence and wait ten seconds: no new `open`, and the settings file doesn't have it. Click Done: exactly one new `open`, and the file has the whole sentence.
- **Restart.** Right-click the sky and choose Quit Othersky. Run `x11 launch "$home/.local/share/othersky/bin/othersky" --login`. Open settings again while off (sliders at 968, 81). Check Large, Fastest and the Thinking level you chose. Save a picture.
- **Proof.** `"$skill/proof.py" "$home" "$proof"` prints no wrong checks.

## Gotchas

- The positions in the scene are for fresh settings with the sky at the top centre.
- A new session remembers nothing of the last one. Wait for a `frame` after its `open` before you take Skydive's picture.
