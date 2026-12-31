#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["package"]["version"])')
export VERSION
if [[ $# -gt 0 && $1 != "v$VERSION" ]]; then
    echo "Expected tag v$VERSION, got $1" >&2
    exit 1
fi
binary=target/release/othersky
if [[ "$(realpath -m "${CARGO_TARGET_DIR:-target}")" != "$(realpath -m target)" || ! -x "$binary" ]]; then
    echo "Build first with cargo build --target-dir target --locked --release -p othersky and unset CARGO_TARGET_DIR." >&2
    exit 1
fi
test -s target/DEPENDENCIES.txt || { echo "Generate the license notices first (see packaging/README.md)." >&2; exit 1; }
grep -q 'ELF 64-bit .*x86-64' <<< "$(file "$binary")"
required=$(readelf --version-info "$binary" | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
if ! printf '%s\n' "$required" GLIBC_2.39 | sort -VC; then
    echo "This build needs $required. Build on Ubuntu 24.04 for the declared glibc baseline." >&2
    exit 1
fi
out=target/packages/$VERSION
mkdir -p "$out"
for format in deb rpm archlinux; do
    nfpm package --config packaging/nfpm.yaml --packager "$format" --target "$out/"
done

folder="othersky-$VERSION-linux-x86_64"
tar -czf "$out/$folder.tar.gz" --transform="s,^target/release/,,;s,^target/,,;s,^,$folder/," \
    "$binary" target/DEPENDENCIES.txt install.py org.othersky.Othersky.desktop assets/othersky.png \
    LICENSE THIRD_PARTY.md assets/*-OFL.txt crates/shortcuts/src/xx-hotkey-v1.xml
notes=$PWD/packaging/release-notes.py
cd "$out"
# nFPM uses ~ for prereleases. Use upload-safe filenames before hashing.
for asset in *'~'*.deb *'~'*.rpm; do
    [[ -f "$asset" ]] || continue
    mv -- "$asset" "${asset//\~/-}"
done
sha256sum -- *.deb *.rpm *.pkg.tar.zst *.tar.gz > SHA256SUMS
python3 "$notes" SHA256SUMS > INSTALL.md
