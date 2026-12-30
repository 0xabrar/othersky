# Testing on real desktops

This guide is for an agent on a virtual machine. You run one desktop, use othersky the way a person would, and look at what happens.

Most of othersky has ordinary tests, and they come first:

| Tests | Run |
|---|---|
| The code | `cargo test --release --workspace` |
| The whole app on X11 | [tests/app/run.sh](../app/README.md) |
| All of that, and each part on a private display | [tests/x11.sh](../x11.sh) |

This guide covers what those can't, such as a real lock screen, a monitor that goes away, or two apps side by side. If you find a way to turn a scenario into an ordinary test, do that and take it out of here.

## Rules

- Use a virtual machine that is only for testing. Never use a person's own computer, not even a hidden screen on it.
- Skydive is always the pretend one from `crates/pretend`. Never use a real account, microphone or password.
- Start the pretend Skydive before the desktop, because othersky may open at login. If othersky ever shows a sign-in code, it's talking to the real service, so stop at once.
- Use the desktop's default settings, and a new temporary home folder for each session.
- Install the build with `./install.py`, as a person would.
- The person's mouse and keyboard come from a separate input device, never through othersky.
- Let the mouse rest for a second before each click. A click right after a move can hide a bug.
- Look at every picture yourself before you call something a pass.
- A check that can't fail proves nothing. For a fix, show the failure before and the pass after.
- Run nothing else on the machine while you measure time, and never lock the screen during another test.
- When you're done, stop your sessions. Touch no process that isn't yours.

## One script per desktop

Each desktop has a page that says how to set it up and what is odd about it, and a script with the same commands everywhere:

| Command | What it does |
|---|---|
| `start` | A fresh session with this desktop, othersky, the pretend Skydive and a test window |
| `shot FILE` | A picture of the screen, not taken by othersky |
| `click X Y`, `move X Y`, `drag X Y X Y` | The person's mouse |
| `human X Y` | A click that has to count as the person's, for a question or to unmute |
| `takeover` | The person moves their mouse a little. It takes over a second, so start it early in the stroke |
| `type TEXT`, `key NAME`, `hold NAME SECONDS` | The person's keyboard |
| `skydive FILE` | Skydive runs a scene from [everyday.py](everyday.py) |
| `seen` | What the test window got, and what the pretend Skydive saw and heard |
| `lock`, `unlock` | The desktop's own lock screen |
| `unplug`, `plug` | The second screen goes away, or comes back |
| `stop` | Ends the session and everything it started |

A scene doesn't wait at its gates. To take a picture at one, split the file there and send the parts one by one. Wait for a new `open` after each lock, unplug or restart before you send more.

Pages: [X11](x11.md), [GNOME](gnome.md), [KDE Plasma](kde.md), [Sway](sway.md), [Hyprland](hyprland.md), [Niri](niri.md).

## Scenarios

Each one says what to do and what has to happen. A desktop's page says which ones it can't do, and why.

### Starting and stopping

1. **Start.** The sky is there and off. There is no other window, no question from the desktop, and nothing is sent.
2. **Turn on.** After the pretend sign-in, one click starts it. GNOME and KDE ask once before they share the screen. Skydive's picture matches the screen. Clicks on the nine points of the grid land within one pixel. Work out the points from the size of the picture Skydive gets, not from the screen.
3. **Stop always stops.** Skydive clicks right beside the sky, and the person clicks stop straight after. It turns off. Skydive's own click on stop or quit does nothing.
4. **Quit.** Right-click the sky and quit. No window and no process of ours is left.
5. **Log in.** A new session shows one sky, turned off. Starting othersky again doesn't make a second one.
6. **Refused.** GNOME and KDE only. The person says no to sharing. One plain message, no second question, and the next click asks again.

### Skydive at work

7. **Draw.** A circle and a wave in one stroke in a real drawing app. No gaps, no straight line at either end, and no button held afterwards.
8. **Shapes.** Pick a tool and a colour, draw a rectangle, move it, resize it by a corner, undo.
9. **Text.** Select text by dragging, replace it, scroll, and move a tab or a slider. Then type, and scroll and click at the same place without moving the mouse first, because some desktops hide it while someone types.
10. **Two apps side by side.** Split the screen between an editor and a drawing app. Skydive types in the first, draws in the second, then goes back and types in the first again. Every click and key lands in the right half. Then copy text in one and paste it in the other. Look for the drawing area, the colours and the handles in a picture first, here and in 8, because they're in another place in each app and version.
11. **Move a window.** By its title bar, then resize it at its edge.
12. **Past the sky.** A five-second drag, and one straight across the sky and its words. The sky doesn't catch either.

### The person wins

13. **Take the mouse.** The person moves their mouse in the middle of a stroke. The stroke ends there and the button is up. Skydive goes on after 1.5 seconds of stillness.
14. **Questions.** The person's click says yes. Skydive's click, key and text don't. While a question is open, Skydive's actions wait. A yes lets them run, so check the yes with nothing waiting. A no, or no answer for 60 seconds, drops them. After a no, all of Skydive's commands fail until the person asks for something new, so type a request before you go on.
15. **Mute.** The person mutes and unmutes. Skydive can mute, but never unmute. Its click can count as done and still be ignored, so look at the sky and not only at the result.

### othersky's own windows

16. **Type to it.** Open the box and type at once, three times. The first letter is never lost. Muting keeps the box open. After Enter and after Escape, the app behind has the keyboard again without a click.
17. **Move the sky.** Drag it to a corner, an edge and the second screen, slowly and fast. It never disappears on the way and stays there after a restart. The app behind keeps the keyboard. Notes, questions and settings open on the side with room.
18. **Settings.** Open every page and go back. Change each control once, close, open again. Everything was kept.
19. **Messages.** Show one right after another, and a question while a message shows. The newest is always visible.

### What Skydive may not touch

20. **Private pages.** On Personal, Account, the typing box and an open question, Skydive's click, drag, scroll and key are all refused. For the question, use the `question` scene and end it with a no, because a yes lets the waiting actions run once it's gone. Keep the typing box open while you check it, because a click beside it can close it. Skydive may change the other settings, and the change works at once. Split that scene at its gates, so each menu has time to open.
21. **Terminals.** Try a terminal on its own, partly behind an editor, and side by side with one. The editor's half always works. For the terminal's half, this is what the code does today:

    | | Type | Click | Scroll |
    |---|---|---|---|
    | X11 | refused | refused | refused |
    | KDE, Sway, Hyprland | refused | refused | refused |
    | Niri | refused | refused only in a floating window | refused only in a floating window |
    | GNOME | allowed | allowed | allowed |

22. **Add.** Sway, Hyprland and Niri only. Skydive's click on Add changes no file.

### Locking and sleeping

23. **Lock.** Lock in the middle of a stroke, with the desktop's shortcut, its menu and by waiting. Within a second of the lock it's off, the button is up, and no more pictures or sound go out. Write down when you asked for the lock and when it came, because some desktops lock late while a button is held.
24. **Unlock.** It stays off until the person clicks, and one click brings it back. Do 23 and 24 three times in a row.
25. **Lock with something open.** After unlocking, the question or settings page is gone, and the question wasn't answered yes.
26. **Sleep.** The same as locking.
27. **Not a lock.** A full-screen video, a dark screen, a program that keeps the screen awake, and another workspace don't turn it off.

### Screens

28. **Unplug the shared screen.** Choose the second screen in the settings first. Moving the sky there doesn't share it. Then unplug it in the middle of a stroke. Within a second it's off and the button is up. Skydive never gets a single picture of the other screen. The sky moves there and says "That screen was unplugged. Click to use this one." Clicking that starts it on that screen. GNOME picks the screen itself, so there it only has to turn off just as fast, and the next click has to bring up GNOME's picker.
29. **Plug it back in.** While it's off and wasn't started since, the sky goes home, the message goes away, and it stays off. If it was started on the other screen since, nothing changes: the settings show that screen, and Skydive and the sky stay there, also after turning it off. On GNOME the message stays, because GNOME doesn't tell us which screen came back. Clicking it still works.
30. **Unplug the other screen.** The session goes on. KDE reconnects by itself within about two seconds. Leave six seconds between two changes there, because a second one within five turns it off with "Screens changed. Click to share again."
31. **Scale and rotation.** At 100%, 150% and 200%, and turned by 90°, the grid still lands, everything fits on the screen, and nothing is blurry.

### Shortcuts

32. **Set one.** It works from another app. Held for two seconds, it acts once. While you choose new keys, the old ones do nothing.
33. **Taken keys.** Where the desktop can tell, it says "Already used. Try other keys." and the old keys go on working. X11 names the app that has them. Use keys the desktop doesn't act on by itself while you press them.
34. **Remove it.** The keys go back to the app in front. A config file is byte for byte what it was before.

35. **Skydive's own.** With its named shortcuts, Skydive opens the launcher (`spotlight`) and goes to the workspace on the right and back (`space_right`, `space_left`). It holds Shift, clicks and lets go, and Shift isn't stuck afterwards.

## How much to run

- **After a change:** scenarios 2, 3, 7, 10, 16, 17, 20, 21, 23, 28 and 32, and everything the change touches. Do it on each desktop the change reaches.
- **Before a merge that touches several desktops:** everything, on all six.

## Report

Write one table with the scenario, pass, fail or not possible here, and one line on what you saw. Name the commit and the versions of the desktop, and link the pictures you looked at. Say what is a limit of the machine and what is a bug in othersky. For a bug, give the cause with its file and line.
