# Notes for changing the code

This page is for people and agents who change othersky. The [README](../README.md#how-it-works) has the short version, and [protocol.md](protocol.md) is what we know about Skydive's messages.

## Rules

1. **One owner of the truth.** `engine` owns the session. The app sends it an `Intent` and draws the `Event`s that come back. Nothing else talks to both sides.
2. **Off is off.** Every way out of a session goes through one path: let go of every held key and button, close the connection, stop the screen, microphone and sound. That path never waits for the network.
3. **The person wins.** Their stop, their mouse and their "no" beat anything Skydive has queued.
4. **Nothing private in logs or errors.** No tokens, account ids, typed text, answers, instructions or session descriptions.
5. **Parse at the edge.** `wire` turns loose JSON into `core` types. Past that point nobody looks at JSON from Skydive.
6. **Say what is untested.** Linux on X11 comes first. Claim nothing for a system nobody ran.

## Parts

Every part is a crate in `crates/` with one owner. `core` holds the shared types and nothing else. Parts depend on `core` and never on each other, except `engine`, which joins them.

[AGENTS.md](../AGENTS.md#where-things-are) lists what each part does.

## What differs between desktops

`crates/desktops` has one short file per desktop, and one for a Wayland desktop we don't know. Each fills in the same type, `Quirks`, by what it means for othersky: who picks the screen, where the typing field lives, what moves while the sky is dragged. Everything else goes by those answers. Only a part that chooses a whole backend asks which desktop it is.

`Quirks` is what we know beforehand. `Abilities` in `core` is what turned out to work in this session.

## The app

The app has three parts, and a message goes through them in this order.

1. `src/controller.rs` gets every message. It adds what only that moment can tell, such as whose click it was, and hands it on as an `Input`.
2. `src/app.rs` holds what is true. An `Input` and the time go in, and a list of things to `Do` comes out. It has no windows, clock, thread or file, so a test can play any desktop. A fact that only makes sense in one state lives inside that state.
3. The controller does what is on the list, in order: through `src/windows.rs` for our windows, and by itself for the engine, the keyboard and the settings file. What comes of it, such as a file that couldn't be saved, goes back in as another `Input`.

`src/windows.rs` never decides whether something should be open. It is the only one that reads the quirks about windows, apart from the windows' own drawing and how `main.rs` makes them.

`src/controller/tests.rs` plays the whole app with windows that exist only in memory. Add a test there for anything a person would notice.

## A session

1. `Start`. The screen is captured once so the layout is known. `account` supplies a token. `link` makes a complete offer, and `account` posts it.
2. The answer comes back, the data channel opens, and Skydive says the session exists. Only that last message means connected. Nothing may click before it.
3. Ten pictures a second go out, also when nothing on the screen changed. That is on purpose. Voice goes out always unless muted.
4. Commands run in order, one at a time, on the hands thread. Each command id gets exactly one result. A request to cancel is seen before the command it cancels runs.
5. A command that points somewhere runs only if a picture with the current layout epoch has really left recently.
6. `Stop`, a failure or Skydive hanging up all take the same path out.

A session stays with the screen it began with, also over a new connection, until the person chooses another. If that screen is unplugged and the person starts it again without it, the screen it gets is their choice from then on, for Skydive and for the sky. If they don't start it, nothing changes, and the old one counts again once it is back. Changing options during a session never throws the person out. Devices, pace, sound and reading aloud change in place. Another screen, thinking and instructions need a new connection. The old session ends at once, even in the middle of a task, and a new one starts in its place. The settings stay open and say how far it is. Instructions count once the person chooses Done or leaves the page, never while they write. The planner needs a new connection too, but it waits until the settings close. The app sends what changes in place at once, and the phrases once the person has finished typing them. Then the engine reconnects once, only when nothing is running. Notes stay up through it, and the task the person typed last is not repeated.

## The person's hand

`Quirks::own_pointer` says whether othersky's black arrow exists. It does on X11, as in the table. On Wayland there is only the normal arrow, which Skydive moves, and othersky's is never made.

| Situation | Cursor |
|---|---|
| Off | Normal |
| On, before othersky uses the mouse | Normal |
| othersky moves or clicks | othersky’s |
| Task done, talking, thinking, answering, asking, muted, Escape twice | Unchanged |
| The person moves or clicks a real mouse | Normal immediately, in place |
| othersky uses the mouse again | othersky’s |
| Session ends, app quits or crashes | Normal, in place |

Hands never moves the pointer back. A click without coordinates uses the current position. Ending work releases held keys and buttons independently of cursor ownership. A resting arrow requests no frames.

Hands hides the X11 cursor with XFixes and reports changes through `Event::Borrowed`. X11 removes the hide request if the process dies. The input thread polls `person()` every 20 ms between commands. Real input takes priority even mid-drag. Before anything it sends, hands checks the intended position and permissions under a server grab. A mismatch fails the command. A held button still needs a cleanup release. A server grab excludes other clients but cannot freeze physical devices.

All of our own rules are in `crates/hands/src/rules.rs`, once for every desktop: what an action means, how the mouse gets somewhere, what is checked, what is held and how it is let go. `trail.rs` tells late reports of our own moves from the person's. When it isn't clear who moved the mouse, Skydive goes on. A desktop (`x11`, `wlr`, `portal`) is a `Desk`: it sends, says where the mouse is, and types in its own way. Where one needs another rule, it says so in a named constant or function with the reason. What only one desktop does, such as KWin slowing the mouse at an edge, is in that desktop's file in `crates/desktops`.

Nothing is sent except through `Desk::guarded`, which does every check and then sends. X11 has its own, because it stops all other clients in between. A `Gate` says what is about to be sent, and so which checks apply:

| | Only for the person | Terminals | The mouse has to be there |
|---|---|---|---|
| Key | Refused | Refused, except modifiers and the window switcher | |
| Button, down or up | Refused | Refused | Yes |
| Wheel | Refused | Refused | Yes |
| A step with a button held | Refused | Refused | On X11 |
| A step with nothing held | Refused, but allowed on X11 | Allowed | On X11 |

- `Stop` turns everything off. `Halt` (Escape twice on a real keyboard) drops the current work and stays on. The app shows "Stopped" for 2 s.
- When the person uses a real mouse, everything waits, typing and keys too, and the app shows "Paused". It goes on after 1.5 s of stillness. If they clicked or typed meanwhile, the waiting commands fail, so Skydive looks at the screen again before it acts.
- On Sway, Hyprland and Niri it also waits while the person types to it, for up to a minute. A move of the mouse there can give the keyboard to the app below, and what they type with it.
- A question is answered by the person alone. No answer in 60 s, a lost window or a stop all mean no. Work queued behind a "no" is dropped. Text typed during a question is a "no" plus a correction, except a plain "yes".

## What Skydive may touch

Decided by the owner on 28 December 2026.

| | |
| --- | --- |
| The rest of othersky's settings | Allowed. It can open them and change them, shortcuts and the shared screen included |
| The Account and Personal pages | Only the person. Personal holds instructions that go out at the start of every session |
| A yes or no question | Only the person, however the answer would arrive: clicked, pressed or typed |
| The "Talk or type" box | Only the person, or Skydive could talk to itself and answer its own questions |
| Terminals | Blocked, where the desktop says which window is where. GNOME says nothing, and Niri only which window has the keys and where floating ones are |
| Any other app | Allowed without asking, like Skydive itself. When Skydive asks for a yes first, such as before sending, the person is asked |

`hands` checks the window under every click and the focused window before every key, at that moment. A refused action fails that one command, and the app says so in a few words. Terminals are known by window class, from a short list and from installed apps that call themselves terminal emulators. A terminal inside another app, such as a code editor, is not recognised.

Keys and clicks made by `hands` never count as the person's: not for a question, not for Escape twice, not for stop, quit or Add. On X11 the device says whose click it was. On Wayland a click is Skydive's where its own last press landed, unless the person pressed too. Where no device can be read, the two also have to come together. When in doubt, stop stops.

othersky's windows stay visible in the picture Skydive gets, so it can find its own settings.

## What the words beside the sky mean

- "Connecting" until Skydive says the session exists. "Listening" always means it hears you. Text typed while connecting is kept and sent once it is ready.
- `src/state.rs` holds the one table of what the sky says, and what wins. It only decides what is shown. `Phase::Working` in the engine lasts up to 10 s after the last step, because Escape twice and held keys depend on it. The sky goes by `Event::Busy`, which ends 4 s after the last step, and by `Event::Talking`, from the speech detector.
- When a session ends by itself, the reason stays until the person has seen it. Quiet time never runs during work or a question. Skydive can report a usage limit directly in a session or with HTTP 429.

## Shortcuts

A new install has none, and nothing is asked of the desktop until the person picks one. Someone who had othersky before keeps Ctrl+Alt+A and Ctrl+Alt+M. `Settings::load` decides that once.

`crates/shortcuts` knows every way to get them, and `Global` is the one way in. X11 grabs the keys itself and answers at once. Elsewhere it finds one `Route` per desktop by trying, which answers later. Either way there is a `State` for each shortcut. The settings draw only the state and know no desktops. Where no route fits, the person gets the line to add themselves.

- Keys count as set, and are saved, only once the desktop confirms them. When new ones are refused, the old ones stay.
- Another program's config changes only after the person clicks Add. Skydive's clicks on Add don't count, and while it is on, neither do keys.
- A line runs othersky by its full path, because the desktop has a PATH of its own. Held keys count as one press.
- On a GNOME without shortcuts in its portal, such as 46, they are custom shortcuts in GNOME's keyboard settings. Only the entries at our own two paths are ours, and all others keep their place. Once ours are there they are used, also after an update to a GNOME that has the portal, so nobody is asked again. When both are cleared, the next start uses the portal.
- A line the person added themselves for the same action counts as set. What can't be taken out of a config still works, so it stays in sight with the line to take out.
- While new keys are chosen, the current ones do nothing.
- On X11 we grab the keyboard while the person presses new keys. On Wayland the settings card has the keyboard, and the desktop holds back its own shortcuts where it can.
- The app id is `org.othersky.Othersky`, the name of the launcher. GNOME refuses one without dots.

## Plan mode

Off unless the person turns it on. It starts only from a request they typed, because that is the only text we have: speech goes straight to Skydive as sound. Without a typed goal, the session works as if plan mode were off, and spoken requests are not held back. While a goal runs, speech still reaches Skydive, and new typed text corrects the goal.

One failed look at the screen is tried again once by the engine. After that the plan pauses, and the app says so.

## Answers on the screen

Skydive decides where text goes, how big it is and what colour it is, and othersky respects all three. Without a size or colour, the person's reply size and white on near-black apply. Text that asks for a dark colour gets a light backing so it can be read. Several notes can be up at once. A note stays until Skydive clears, erases or replaces it, so a checklist can stay up through several requests. One exception keeps old answers from piling up: when a request was answered with a single note, the next request's first plain note takes its place. Text drawn again in the same place changes there, without leaving and coming back. Nothing vanishes on a timer.

We ask Skydive for about five words. We never cut what it sends.

## Tests

Offline, fast, and about behaviour a person or the service would notice. Each part has a fake for its outside: a local HTTP server, a second WebRTC peer, a hidden X screen. `engine` has one end-to-end test with a fake Skydive over a real local WebRTC connection. Never use a real account, microphone, speaker or the display on `:0`.

### Pretend Skydive

Run `crates/pretend/test.sh` from the workspace to play every scene against the built-in test client. It needs cached Cargo dependencies, D-Bus, Xvfb and espeak-ng. It uses private displays and pipes speech to memory. The silence test shortens the wait. The standalone server expects the app's full 60-second timeout.

For the debug app, run `cargo run --offline -j 2 -p othersky-pretend -- task --windows` on a private 960×600 Xvfb screen, with an isolated home, D-Bus and fake audio. Copy the printed `OTHERSKY_PRETEND=http://127.0.0.1:<port>` into the app environment. Use that exact base for both account issuer and service, and the planner. Keep all paths including `/realtime/sd` and `/backend-api/codex/responses`. The browser uses a localhost callback on a temporary port in tests and the first available port of 1455 and 1457 in production. The fixture uses OpenSSL 3 or later to generate a temporary signing key. Use no proxy, external sign-in fallback, real credentials or CA certificate. Release builds must reject the override.

Bind ICE to `127.0.0.1:0` only, without STUN or TURN servers. Gather before posting. Use the SDP fingerprint for DTLS, negotiated ordered channel 0, H.264 packetization mode 1 and Opus at 48 kHz. The peer sends `session.created` on open.

Use `list` for scene names or `all` for one offer per scene in order. Share the whole screen at 1:1 with no window manager. Place Account over (700, 420) and the question over (700, 520) for those scenes. Answer yes, no or leave the question alone as named. Deny the question in the protection scene. Enable step planning and submit a goal for `planner`. Window checks are optional with `--windows`. They compare actual input in memory and report counts only.

Append `--short-login` to trigger refresh, or `endpoint=fault` for any of `browser`, `exchange`, `refresh`, `offer`, `planner`. Faults are `refuse`, `expired`, `used`, `slow` (25 seconds) and `gone` (disconnect).
