#!/bin/bash
# For a fresh disposable VM only. Run as the test account.
set -euo pipefail
[[ $EUID != 0 && -z ${DISPLAY-}${WAYLAND_DISPLAY-} ]] && systemd-detect-virt --quiet --vm || exit 2
case ${1-} in
    gnome) packages=(gnome-shell xwayland xdg-desktop-portal-gnome) ;;
    kde) packages=(kwin-wayland libkscreen-bin xdg-desktop-portal-kde) ;;
    sway) packages=(sway xdg-desktop-portal-wlr wtype) ;;
    hyprland) packages=(hyprland xdg-desktop-portal-hyprland wtype) ;;
    niri) packages=(niri xdg-desktop-portal-gnome wtype) ;;
    *) exit 2 ;;
esac
sudo apt-get update
packages+=(build-essential cmake pkg-config clang libclang-dev libssl-dev libpipewire-0.3-dev
    libwayland-dev libxkbcommon-dev libasound2-dev libpulse-dev libvulkan1 libegl1
    mesa-vulkan-drivers libgl1-mesa-dri libfontconfig1-dev libopus-dev git curl ca-certificates
    dbus-x11 dbus-user-session pipewire pipewire-pulse wireplumber pulseaudio-utils espeak-ng xdg-desktop-portal
    xdg-desktop-portal-gtk python3-gi gir1.2-gtk-4.0 python3-pil python3-dbus python3-evdev
    python3-gst-1.0 gstreamer1.0-pipewire gstreamer1.0-plugins-good gstreamer1.0-plugins-base
    ffmpeg fonts-noto-color-emoji fonts-dejavu-core)
sudo apt-get install -y --no-install-recommends "${packages[@]}"
dpkg-query -W "${packages[@]}"
if ! command -v rustup >/dev/null; then
    curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal
    export PATH="$HOME/.cargo/bin:$PATH"
fi
rustup toolchain install stable --profile minimal
rustc --version
cargo --version
sudo modprobe uinput
echo uinput | sudo tee /etc/modules-load.d/othersky-test.conf
echo 'KERNEL=="uinput", GROUP="input", MODE="0660"' | sudo tee /etc/udev/rules.d/90-othersky-test.rules
sudo usermod -aG input "$USER"
sudo touch /etc/othersky-test-vm
echo "Power off. Disconnect sound devices, then boot to a text console."
