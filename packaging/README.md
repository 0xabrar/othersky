# Linux releases

The **Linux packages** workflow builds once on Ubuntu 24.04 for x86-64. Run it manually to download the files for testing. Pushing a new tag matching the version in the root Cargo.toml (for example, `v0.1.0`) creates a draft GitHub release. Review the draft and publish it separately.

To build on Ubuntu 24.04 with the [build dependencies](../docs/agent-install.md#packages), Python 3.11 or newer and [nFPM](https://nfpm.goreleaser.com/) 2.49.2 and [cargo-about](https://github.com/EmbarkStudios/cargo-about) 0.9.3 on PATH, run these commands from the project root.

```sh
cargo build --locked --release -p othersky
python3 packaging/notices.py > target/DEPENDENCIES.txt
cargo-about generate --locked -c packaging/about.toml packaging/licenses.hbs >> target/DEPENDENCIES.txt
packaging/package.sh
```

Each directory under `target/packages/` contains a Debian package, an RPM, an Arch package, a per-user archive and `SHA256SUMS`. The native packages use the system package manager. The archive includes the same executable and the per-user installer.

## Before publishing

1. Run `sha256sum -c SHA256SUMS` from the version directory.
2. Test each [installation method](../README.md#download-a-release) on a clean virtual desktop. Check that app search finds **Othersky**, the icon appears, `command -v othersky` points to the expected location and `othersky --demo` opens. Check that the archive installs without Cargo.
3. Install over a previous version and check that settings survive. Remove the app and check that the launcher and command disappear.
4. When changing the toolchain or dependencies, check the ELF library requirements against all three dependency lists in [nfpm.yaml](nfpm.yaml). Keep the release notes clear about the CPU and glibc requirements.
