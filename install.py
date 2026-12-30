#!/usr/bin/env python3
from contextlib import suppress
import filecmp
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys

root = Path(__file__).resolve().parent
home = Path.home()
data = Path(os.getenv("XDG_DATA_HOME") or home / ".local/share")
config = Path(os.getenv("XDG_CONFIG_HOME") or home / ".config")
binary = data / "othersky/bin/othersky"
launcher = data / "applications/org.othersky.Othersky.desktop"
login = config / "autostart" / launcher.name
short = home / ".local/bin/othersky"
icon = data / "icons/hicolor/512x512@2/apps/othersky.png"

if len(sys.argv) > 1:
    built = Path(sys.argv[1]).resolve(strict=True)
elif not (root / "Cargo.toml").is_file():
    built = root / "othersky"
    if not built.is_file() or not os.access(built, os.X_OK):
        sys.exit("The archive's othersky executable is missing or isn't executable.")
    loader = Path("/lib64/ld-linux-x86-64.so.2")
    if platform.machine() != "x86_64" or not os.access(loader, os.X_OK):
        sys.exit("This download requires x86-64 Linux with glibc. Build from source instead.")
    check = subprocess.run(
        [loader, "--list", built], env=dict(os.environ, LC_ALL="C"),
        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
    )
    # A missing symbol version can be reported on stderr with exit status zero.
    if check.returncode or b"not found" in check.stderr:
        sys.stderr.buffer.write(check.stderr)
        sys.exit("This download can't run here. Nothing was installed.")
else:
    target = Path(os.getenv("CARGO_TARGET_DIR") or root / "target").resolve()
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "-j", "4", "-p", "othersky"],
        cwd=root,
        env=dict(os.environ, CARGO_INCREMENTAL="0", CARGO_TARGET_DIR=str(target)),
        check=True,
    )
    built = target / "release/othersky"
for path in (binary, launcher, icon):
    path.parent.mkdir(parents=True, exist_ok=True)
temp = binary.with_suffix(".new")
shutil.copy(built, temp)
temp.replace(binary)
shutil.copy(root / "assets/othersky.png", icon)
old_icon = data / "icons/hicolor/1024x1024/apps/othersky.png"
with suppress(OSError):
    if not old_icon.is_symlink() and filecmp.cmp(old_icon, icon, shallow=False):
        old_icon.unlink()
command = str(binary).replace("%", "%%")
for char in ("\\", '"', chr(96), "$"):
    command = command.replace(char, "\\" + char)
command = command.replace("\\", "\\\\")
entry = (root / launcher.name).read_text()
launcher.write_text(entry.replace("Exec=othersky", f'Exec="{command}"'))
try:
    prefs = json.loads((config / "othersky/settings.json").read_bytes())
except (OSError, ValueError):
    prefs = {}
if not isinstance(prefs, dict) or prefs.get("openAtLogin") is not False:
    login.parent.mkdir(parents=True, exist_ok=True)
    login.write_text(entry.replace("Exec=othersky", f'Exec="{command}" --login'))
else:
    print("Open at login is off in your saved settings. Skipping the startup entry.")
# Both had another name before. One that isn't ours stays.
for old in (launcher, login):
    old = old.with_name("othersky.desktop")
    with suppress(OSError, ValueError):
        if f'Exec="{command}"' in old.read_text():
            old.unlink()
short.parent.mkdir(parents=True, exist_ok=True)
if not os.path.lexists(short):
    short.symlink_to(binary)
elif short.resolve() != binary.resolve():
    print(f"{short} is something else, so it stays as it is.")

for utility, directory in (
    ("update-desktop-database", launcher.parent),
    ("gtk-update-icon-cache", icon.parents[2]),
):
    if shutil.which(utility):
        flags = ["-f", "-t"] if utility == "gtk-update-icon-cache" else []
        subprocess.run([utility, *flags, str(directory)], check=False)
