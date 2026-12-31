---
name: verify-othersky
description: Runs the real othersky on a private Linux desktop against a pretend Skydive, uses it the way a person would, and saves proof. Use after a change to othersky that someone could notice, before calling a fix done, or when asked whether something in the app really works.
---

# Verify othersky

othersky is a desktop app: a small sky on the screen that lets Skydive see, click, type and draw. You play two people. You are the person at the computer, with a mouse and keyboard of your own, and you are Skydive, through the pretend one in `crates/pretend`. The app, its connection, its clicks and its pictures are real. Only OpenAI's side is pretend, so this never says how clever Skydive is.

## Where to run it

- Use a virtual machine that is only for testing. Never use a person's own computer, not even a hidden screen on it.
- Never use a real account, microphone or password. If othersky shows a sign-in code, it's talking to the real service, so stop at once.
- One session per machine. The scripts refuse a second one. Never use or stop a session you didn't start.

This page uses X11 with Xfce, which needs the least. The same commands exist for the [other desktops](../../../tests/desktops/README.md#one-script-per-desktop). Use the desktop your change is about.

Is a scripted run enough? `tests/app/run.sh NAME` plays one scene from start to end on a hidden screen and checks it. See [tests/app](../../../tests/app/README.md). Come back here for what it doesn't cover, or to look for yourself.

## Launch

You need Debian sid, sudo, `systemd-detect-virt` (from `systemd`), `/dev/uinput`, no sound hardware, and about 8 GB free. Run this from the checkout, as a normal user, from a console without a display. The first `setup` installs packages and builds, which takes a while. Run `setup` once. After a change, stop the session, rebuild and start again.

```sh
x11() { sudo tests/desktops/x11.sh "$@"; }
skill=.agents/skills/verify-othersky
x11 setup      # First time only. This builds too.
# To rebuild after a change instead:
# CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked -j4 -p othersky -p othersky-pretend
home=$(x11 start)
proof=$(mktemp -d /tmp/othersky-proof.XXXXXXXX)
```

`start` makes a new home folder, installs the build there, logs in to Xfce and prints the folder. It comes back once the sky is on the screen. If it fails, check `$(cat /run/othersky-x11)/session.log` and `desktop.log` before stopping your session. It isn't signed in yet. For a page that starts off, stop after `approved`.

```sh
x11 click 960 32        # The sky. It asks for a sign-in.
x11 click 960 125       # The message under it. The pretend browser says yes by itself.
until [ -e "$home/approved" ]; do sleep .2; done
x11 click 960 32        # Now it turns on.
until grep -q '"event":"open"' "$home/live"; do sleep .2; done
```

It's ready when `open` is there. Nothing you send before that arrives. Wait for the first `frame` before taking a picture.

## Doctor

```sh
"$skill/doctor.sh"
```

It changes nothing. It says whether a session is up, whether it's yours, whether the build is newer than the code and is the one that runs, and whether Skydive is the pretend one. Run it first when anything looks off.

## Drive

| As the person | |
|---|---|
| `x11 click X Y [right]`, `x11 move X Y`, `x11 drag X Y X Y [SECONDS]` | Mouse, in pixels of the 1920×1080 screen |
| `x11 type TEXT`, `x11 key ctrl+alt+y`, `x11 hold NAME SECONDS` | Keyboard |
| `x11 launch APP` | Starts an app, such as `mousepad` |

| As Skydive | |
|---|---|
| `python3 tests/desktops/everyday.py SCENE >"$proof/SCENE.json"` | Writes a ready scene. [EVERYDAY.md](../../../tests/desktops/EVERYDAY.md) says what each needs. For settings, questions and Personal, use the scripts on their pages |
| `x11 skydive FILE` | Plays it |
| `x11 picture "$home/NAME.ppm"` | Saves what Skydive sees. The name has to be new |

You can write a scene yourself. It's a JSON array: an object is a command with the result you expect, a number is a pause in milliseconds, and a text prints its name so that you can find the place.

```json
[{"id": "one", "ok": true, "command": {"type": "computer.click", "x": 640, "y": 396}}, 500, "clicked"]
```

- Skydive's positions belong to its picture, 1280×720. Multiply by 1.5 for the screen.
- othersky's windows have no names you can look up. Take a picture, look at it, and work out where to click. The sky starts at (960, 32) on the screen.
- `x11 seen` prints what the test window got and what the pretend Skydive saw. Wait for a line there, not for a fixed time.

## Evidence

Everything goes into `$proof`, which `stop` never touches.

```sh
x11 shot "$proof/1-before.png"
# do it
x11 shot "$proof/2-after.png"
"$skill/proof.py" "$home" "$proof"
```

`proof.py` copies what both sides saw and the saved settings, and prints a verdict. It says `NOT PROVEN` for a wrong result. With no commands it exits with `NOTHING CHECKED`. Use the pictures and logs for those pages.

What counts as proof:

- The real way in. Click the sky, and don't change files or call functions.
- Before and after, not only the end.
- What it did, not only what it says. A click that counts as done must also be in the test window's events. A setting must be in the file and still be there after a restart.
- Your own eyes. Look at every picture before you call it a pass.
- For a fix, the same steps on the old build have to fail.

## Cleanup

```sh
x11 stop
ls "$proof"
```

`stop` ends the private desktop and everything in it. The home folder stays in `/tmp`, so you can still look. Stop after a failed run too. Never stop anything by its name.

## Extended desktop checks

Use the [guide index](../../../tests/desktops/README.md#choose-a-guide) for display privacy, consent, reconnects, network failure, audio, service recovery, long sessions and system integration. Run the relevant steps after the control click. Copy the evidence before stopping the test session.

## Features

[features/README.md](features/README.md) lists what a person can do, with exact steps. Rarer things, such as locking, unplugging a screen or a second desktop, are in [tests/desktops](../../../tests/desktops/README.md#scenarios).
