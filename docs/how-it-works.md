[← Back to othersky](../README.md)

# How it works

Skydive runs at OpenAI and decides what to do next. The othersky app runs on your computer. It shares your selected screen, checks incoming requests, and carries them out on your desktop.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="images/layers-dark.svg">
    <img src="images/layers-light.svg" width="480" alt="The interface sends requests to the session engine and receives events. Link, Senses, Hands and Ink implement its four main interfaces. Hands checks input rules before using a desktop adapter.">
  </picture>
</p>

## Who decides what happens?

When you click the cloud icon, the [controller](../src/controller.rs) passes the click to [app.rs](../src/app.rs). The app decides whether to start a session or show a sign-in prompt. The controller then sends the command to the engine or asks [windows.rs](../src/windows.rs) to open the prompt.

The [engine](../crates/engine/src/session.rs) owns the connection and runs one action at a time. It sends [events](../crates/core/src/engine.rs) back to the interface so the cloud can show **Listening** or **Working**. Each session has its own inbox. A late reply from an old session can't move the pointer in a new one.

## How does an action reach the desktop?

The engine uses [four interfaces](../crates/engine/src/ports.rs). **Senses** captures the screen and audio. **Link** carries them over WebRTC and receives requests. **Hands** controls the mouse and keyboard. **Ink** draws notes in a separate window so you can click through to the app underneath.

Before a click, the engine checks that it recently sent a picture of the current screen layout. Unplugging a monitor can put a different window at the same coordinates. [Hands](../crates/hands/src/rules.rs) checks whether you've taken over and whether the target is protected. The [desktop adapter](../crates/hands/src/lib.rs) handles the actual click.

## Why does behavior vary by desktop?

A [desktop profile](../crates/desktops/src/lib.rs) describes what the desktop normally supports. The [session capabilities](../crates/core/src/desktop.rs) describe what works with the permissions and devices available this time. On GNOME, for example, you can share your screen without granting mouse or keyboard control.

Even with permission, the desktop determines which windows othersky can identify. On Niri, othersky can tell when a terminal has keyboard focus, but it can't locate every tiled terminal under the pointer. That's why [terminal protection](scenarios.md#terminal-protection) differs for typing and clicking.

[Desktop support](../README.md#supported-environments) · [Architecture notes](architecture.md) · [Protocol details](protocol.md)
