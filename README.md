<p align="center">
  <img src="docs/images/icon.png" width="84" alt="">
</p>

<h1 align="center">othersky</h1>

<p align="center">
  <strong>Use OpenAI’s <a href="https://learn.chatgpt.com/docs/features/skydive">Skydive</a> on Linux.</strong><br>
  Speak or type to control your apps. Built with Rust and <a href="https://github.com/anomalyco/rune">Rune</a> for a blazing fast native experience.
</p>

<p align="center">
  <img alt="Linux, X11 and Wayland" src="https://img.shields.io/badge/Linux-X11_%2B_Wayland-3178c6">
  <img alt="Built with Rust" src="https://img.shields.io/badge/built_with-Rust-orange?logo=rust">
  <img alt="UI built with Rune" src="https://img.shields.io/badge/UI-Rune-7957c5">
  <img alt="MIT License" src="https://img.shields.io/badge/license-MIT-green">
</p>

<p align="center">
  <a href="docs/images/webrtc.mp4">
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/webrtc.png">
      <img src="docs/images/webrtc.webp" width="520" alt="Open the short video mock-up of othersky drawing a WebRTC diagram in Excalidraw.">
    </picture>
  </a>
  <br>
  <em>“Draw me a quick diagram of how WebRTC works.”</em>
</p>

## Install

You need a ChatGPT account with [access to Skydive](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows).

**With a coding agent**, paste this request into your chat.

```text
Install othersky from https://github.com/0xabrar/othersky.
Read docs/agent-install.md first. Tell me what you’ll change
and wait for my OK before installing anything.
```

### Download a release

On x86-64 Linux with glibc 2.39 or newer, check [GitHub Releases](https://github.com/0xabrar/othersky/releases) for your package. If there's no matching download yet, build from source below.

| Distribution | Download | Install from the download folder |
| --- | --- | --- |
| Ubuntu, Debian | `.deb` | `sudo apt install ./othersky_0.1.0-1_amd64.deb` |
| Fedora | `.rpm` | `sudo dnf install ./othersky-0.1.0-1.x86_64.rpm` |
| Arch Linux | `.pkg.tar.zst` | `sudo pacman -U ./othersky-0.1.0-1-x86_64.pkg.tar.zst` |

For a per-user install, extract the **Linux x86-64** `.tar.gz` and run `./install.py` inside. It uses the included binary and needs [runtime libraries](docs/agent-install.md#downloads). GitHub's **Source code** archives require a build.

### Build from source

Install [Rust](https://rustup.rs) and the [packages for your distribution](docs/agent-install.md#packages). Then run these commands.

```sh
git clone https://github.com/0xabrar/othersky
cd othersky
./install.py
```

### Start othersky

Search your apps for **Othersky** or run `othersky` in a terminal. If the command isn’t on your PATH after a per-user install, run `~/.local/bin/othersky`. Sign in with ChatGPT. Click the cloud to start sharing. To stop, hover over the cloud and click the square.

## Settings

Hover over the cloud and click the sliders. Slow the pointer down to follow each click, have replies read aloud, or set your own phrases to start and stop sharing.

[Take a tour of Settings](docs/settings.md)

## Supported environments

| Environment | Screen capture | Click-through ink | Input & hotkeys | Audio |
|---|---|---|---|---|
| **X11** | MIT-SHM + XDamage | X Shape input regions | XTEST<br>Hotkeys via XGrabKey | PulseAudio |
| **GNOME**<br>Wayland | ScreenCast portal + PipeWire | Xwayland + X Shape | RemoteDesktop + `reis` (EIS)<br>GlobalShortcuts portal or GNOME Settings | PulseAudio |
| **KDE Plasma**<br>Wayland | ScreenCast portal + PipeWire | `wlr-layer-shell` per display | RemoteDesktop + `reis` (EIS)<br>GlobalShortcuts portal | PulseAudio |
| **Sway**<br>Wayland | `ext-image-copy-capture` or `wlr-screencopy` | `wlr-layer-shell` per display | Virtual pointer and keyboard<br>Sway `bindsym` | PulseAudio |
| **Hyprland**<br>Wayland | `ext-image-copy-capture` or `wlr-screencopy` | `wlr-layer-shell` per display | Virtual pointer and keyboard<br>`xx-hotkey-v1` or Hyprland bindings | PulseAudio |
| **Niri**<br>Wayland | `ext-image-copy-capture` or `wlr-screencopy` | `wlr-layer-shell` per display | Per-display pointer and virtual keyboard<br>Niri KDL bindings | PulseAudio |

Audio also works through PipeWire's PulseAudio service.

[Compare 35 desktop scenarios](docs/scenarios.md) · [Report an issue](https://github.com/0xabrar/othersky/issues)

## How it works

Share one screen and ask for help by voice or text. Skydive can point things out with notes, click buttons, type, and scroll in your apps. Move your mouse to take over at any time.

[See how the code fits together](docs/how-it-works.md)

## Privacy

othersky is an unofficial client. While you share, your screen and unmuted microphone audio go directly to OpenAI. See [OpenAI’s privacy policy](https://openai.com/policies/privacy-policy/).

Logging is off by default. `--log-words` saves conversation text locally.

[Terminal protection varies by desktop](docs/scenarios.md#terminal-protection). othersky can't recognize terminals embedded in other apps. Screen readers can't read othersky's own windows yet.

## License

[MIT](LICENSE) · [Third-party notices](THIRD_PARTY.md)
