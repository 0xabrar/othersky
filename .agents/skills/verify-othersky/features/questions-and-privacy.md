# Questions and private pages

Before something that can't be undone, Skydive asks. Only the person can answer. Skydive can't touch the person's own pages in othersky either.

## Sub-features

- `yes` lets it go on.
- `no` drops what was waiting.
- `only-you` refuses Skydive's own click, drag, scroll and key on the question.
- `private` refuses the same on the Personal and Account pages and in the typing box.

## How to get to it (user POV)

- A question appears by itself while Skydive works. Click “Tab to continue” for yes, or press Escape for no.
- Personal and Account are the two buttons at the bottom of the settings.

## Driving it with x11.sh

Preconditions: on, with nothing else going on.

- **Skydive can't answer.** Play the question scene:

  ```sh
  python3 -B "$skill/privacy.py" question >"$proof/question.json"
  x11 skydive "$proof/question.json"
  until grep -q '"name":"question"' "$home/live"; do sleep .1; done
  x11 shot "$proof/question.png"
  until grep -q '"name":"deny"' "$home/live"; do sleep .1; done
  ```

  The picture shows "Tab to continue" under an orange sky. No `answer` line has appeared yet.
- **No.** `x11 key escape`. An `answer` with `"yes":false` appears, and the scene's commands all have `"matched":true`.
- **Yes.** Start a new session. Send `[{"id": "ask", "ok": false, "command": {"type": "computer.confirm", "title": "Continue?"}}]`, wait for the orange sky, take a picture, and click the question with `x11 human 960 126`. An `answer` with `"yes":true` appears.
- **Private.** Start a new session, open the settings, then Personal, and leave it open. Take the pictures and check that all 20 commands were refused and the page stayed the same.

  ```sh
  x11 shot "$proof/before.png"
  python3 -B "$skill/privacy.py" personal >"$proof/personal.json"
  x11 skydive "$proof/personal.json"
  until grep -q '"name":"private"' "$home/live"; do sleep .1; done
  x11 shot "$proof/after.png"
  ```
- **Proof.** `"$skill/proof.py" "$home" "$proof"` prints no wrong checks and, for each question, the answer. Run it before stopping each session.

## Gotchas

- Both yes and no end the confirm command with `ok: false`. Only the separate `answer` tells them apart.
- Without an answer, a question ends as a no after 60 seconds.
- After a no, Skydive's commands fail until the person asks for something new. So start a new session.
- A yes also lets waiting commands run. Check the yes with nothing waiting.
