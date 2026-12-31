import os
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
print("""## Verify your download

You need x86-64 Linux with glibc 2.39 or newer. Download the package for your system and `SHA256SUMS` from this release into an empty folder.
""")
if os.getenv("GITHUB_EVENT_NAME") == "push" and os.getenv("GITHUB_REF_TYPE") == "tag":
    repo = os.environ["GITHUB_REPOSITORY"]
    print(f"""### GitHub build attestation

GitHub Actions signed a build attestation for the four packages and `SHA256SUMS`. To check that the manifest came from [this commit](https://github.com/{repo}/commit/{os.environ["GITHUB_SHA"]}), sign in to [GitHub CLI](https://cli.github.com/) 2.68.0 or newer and run this command in the download folder.

```sh
gh attestation verify SHA256SUMS --repo {repo} \\
  --signer-workflow {repo}/.github/workflows/packages.yml \\
  --source-ref {os.environ["GITHUB_REF"]} \\
  --source-digest {os.environ["GITHUB_SHA"]}
```

If verification fails, stop. To check a package directly, replace `SHA256SUMS` in the command with its filename.
""")
print(f"""### Check the package

Run this command in the download folder.

```sh
LC_ALL=C sha256sum --check --strict --ignore-missing SHA256SUMS
```

Continue only if the command succeeds and prints `OK` for the exact filename you downloaded. The packages have no native package signatures.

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
