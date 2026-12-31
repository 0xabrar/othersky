import re
import sys
from pathlib import Path

manifest = Path(sys.argv[1]).read_text()
files = []
for line in manifest.splitlines():
    if not re.fullmatch(r"[0-9a-f]{64}  othersky[-_][A-Za-z0-9._+-]+", line):
        sys.exit(f"Unexpected SHA256SUMS entry: {line}")
    files.append(line.split()[1])


def package(suffix):
    matches = [name for name in files if name.endswith(suffix)]
    if len(matches) != 1:
        sys.exit(f"Expected one {suffix} package, found {len(matches)}")
    return matches[0]


archive = package(".tar.gz")
if len(files) != 4:
    sys.exit("Expected four release downloads")
print(f"""## Verify your download

You need x86-64 Linux with glibc 2.39 or newer. Download the package for your system and `SHA256SUMS` from this release into an empty folder. Run this command there.

```sh
LC_ALL=C sha256sum --check --strict --ignore-missing SHA256SUMS
```

Continue only if the command succeeds and prints `OK` for the exact filename you downloaded. The packages are unsigned.

## Install

Choose one method. Run the command from the same folder.

**Ubuntu or Debian**

```sh
sudo apt install ./{package(".deb")}
```

**Fedora**

```sh
sudo dnf install ./{package(".rpm")}
```

**Arch Linux**

```sh
sudo pacman -U ./{package(".pkg.tar.zst")}
```

**Per-user install**

This archive includes the executable. You need Python 3 and the [runtime libraries](https://github.com/0xabrar/othersky/blob/main/docs/agent-install.md#downloads). Run without sudo.

```sh
tar -xzf {archive} && ./{archive.removesuffix(".tar.gz")}/install.py
```

### SHA-256 checksums

```text
{manifest.rstrip()}
```
""")
