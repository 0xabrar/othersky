# Install othersky for someone

You are a coding agent, and someone asked you to install othersky on their computer. Follow the steps in order.

## 1. Look first

Change nothing yet. Find out:

- The desktop: `echo $XDG_SESSION_TYPE $XDG_CURRENT_DESKTOP`. Any desktop on `x11` works. On `wayland` it has to be GNOME, KDE Plasma, Sway, Hyprland or Niri. With another one, stop and tell them.
- On GNOME with Wayland, that XWayland is installed: `command -v Xwayland`.
- The distribution in `/etc/os-release`, the CPU (`uname -m`) and libc (`getconf GNU_LIBC_VERSION`). Check [Releases](https://github.com/0xabrar/othersky/releases) for a compatible download.
- Whether the package manager already owns `/usr/bin/othersky`. Also check `type -a othersky` and `${XDG_DATA_HOME:-$HOME/.local/share}/othersky/bin/othersky`. Update the existing install in place. A user copy can hide a system copy in both app search and the terminal.
- For a source build only, the [build packages](#packages) and about 6 GB of free space.
- That their ChatGPT plan includes Skydive: [who can use it](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows). Ask them.

## 2. Ask

Tell them what is missing, what you will install and where it goes. Say that:

- A native package installs `/usr/bin/othersky` and an app launcher for everyone. Each person can enable **Open at login** in Settings.
- The Linux archive and source installer put the app in `~/.local/share/othersky` by default and link `~/.local/bin/othersky`. They add a launcher and open the app at login with sharing off, unless the saved **Open at login** preference is off. A previous package or demo run may have saved that preference.
- While it's on, OpenAI gets their voice and a live picture of their screen, and Skydive can use their mouse and keyboard.

Wait for their OK.

## 3. Install

Quit othersky before updating. Use one installation method. For an update, repeat that method with the new version, then reopen the app. Local packages do not add an update repository.

### Downloads

Use the matching x86-64 asset on glibc 2.39 or newer. Download it and `SHA256SUMS` from the same release into an empty directory. Run `LC_ALL=C sha256sum --check --strict --ignore-missing SHA256SUMS` there. Stop unless the command succeeds and reports `OK` for the exact filename you downloaded.

Use the exact filename you verified in the install command. These examples are for 0.1.0. For another version, use its release page.

- **Ubuntu or Debian** — `sudo apt install ./othersky_0.1.0-1_amd64.deb`
- **Fedora** — `sudo dnf install ./othersky-0.1.0-1.x86_64.rpm`
- **Arch** — `sudo pacman -U ./othersky-0.1.0-1-x86_64.pkg.tar.zst`

The package manager resolves dependencies. If it reports a conflict, stop and explain it.

For a per-user install on a compatible desktop, extract the verified archive (`othersky-0.1.0-linux-x86_64.tar.gz` for 0.1.0), enter the extracted directory and run `./install.py` without sudo. This needs Python 3, Vulkan, X11 and Wayland client libraries, libxkbcommon and its X11 extension, Opus, PipeWire, PulseAudio client libraries and tools (`pacat`, `pactl`), `xdg-open` and `setsid`. Install `espeak-ng` for spoken replies. Check `ldd ./othersky` for missing libraries. Also check for `libvulkan.so.1` and, on X11 or GNOME, `libxkbcommon-x11.so.0` with `ldconfig -p`. The app loads those at runtime. No Rust toolchain is needed for downloads.

### From source

If there's no compatible release or the user wants to build, install the missing packages first, then Rust.

```sh
git clone https://github.com/0xabrar/othersky
cd othersky
./install.py
```

The first build takes about 10 minutes. To update, run `git pull` and `./install.py` again.

### Packages

A current Rust from [rustup.rs](https://rustup.rs), and from their package manager:

| Linux | Packages |
| --- | --- |
| Debian, Ubuntu | `git python3 g++ make cmake pkg-config libclang-dev libopus-dev libpipewire-0.3-dev libpulse-dev libxkbcommon-dev libxkbcommon-x11-0 pulseaudio-utils espeak-ng` |
| Fedora | `git python3 gcc-c++ make cmake pkgconf-pkg-config clang-devel opus-devel pipewire-devel pulseaudio-libs-devel libxkbcommon-devel libxkbcommon-x11 pulseaudio-utils espeak-ng` |
| Arch | `git python gcc make cmake pkgconf clang opus pipewire libpulse libxkbcommon libxkbcommon-x11 espeak-ng` |

`pulseaudio-utils` is needed to run othersky too, also where PipeWire plays the sound. Don't replace their sound server. othersky draws with Vulkan, which nearly every desktop already has.

## 4. Check

- Check `command -v othersky` and resolve the path with `readlink -f`. For a per-user install, check that `~/.local/bin` is on their PATH. Report a conflicting command or a missing PATH entry before editing shell files.
- Confirm `org.othersky.Othersky.desktop` is in the system or user applications directory and **Othersky** appears in app search. Launchers that only search PATH use the command instead.

Don't sign in for them, and don't turn it on. Both are theirs to do.

## 5. Tell them

- Open **Othersky** from their apps and sign in with ChatGPT in the browser.
- Click the small sky to turn it on. To turn it off, point at the sky and click the square button under it. They can choose keys for both in its settings, under **Start and stop**.
- GNOME and KDE ask them to share the screen and allow the mouse and keyboard the first time. That's their desktop asking, not othersky. In GNOME's window, **Allow Remote Interaction** is off at first. Without it Skydive can see the screen, but not click or type.
- On Sway, Hyprland and Niri, opening at login may need one click on **Add** in the settings, under **Account**.
- What you installed, and anything that went wrong, with the exact error.

## Remove it

Clear the keyboard shortcuts and switch off **Open at login** in Settings before quitting. That removes entries the app added to desktop configuration. Leave manually added lines alone.

For a native package, use `sudo apt remove othersky`, `sudo dnf remove othersky` or `sudo pacman -R othersky` as appropriate.

For a per-user install, move only these app files to the trash, adjusting for custom XDG directories.

- `~/.local/share/othersky`
- `~/.local/bin/othersky`, if it links to the folder above
- `~/.local/share/applications/org.othersky.Othersky.desktop`
- `~/.config/autostart/org.othersky.Othersky.desktop`
- `~/.local/share/icons/hicolor/512x512@2/apps/othersky.png`

Keep settings in `~/.config/othersky` and sign-in data in `~/.local/state/othersky` unless the user explicitly asks to erase them.
