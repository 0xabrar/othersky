import json
from pathlib import Path
import subprocess

metadata = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--format-version", "1",
    "--filter-platform", "x86_64-unknown-linux-gnu",
]))
roots = {p["name"]: Path(p["manifest_path"]).parent for p in metadata["packages"]}
rune = roots["rune"].parents[1]
for name, path in [
    ("Rune", rune / "LICENSE"),
    ("Rune third-party notices", rune / "THIRD_PARTY_NOTICES.md"),
    ("OpenH264", roots["openh264-sys2"] / "upstream/LICENSE"),
]:
    print(name, path.read_text(), sep="\n\n", end="\n\n")
