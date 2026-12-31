# Linux releases

The **Linux packages** workflow builds once on Ubuntu 24.04 for x86-64. Run it manually to download the files for testing. Pushing a new tag matching the version in the root Cargo.toml (for example, `v0.1.0`) creates a draft GitHub release. Review the draft and publish it separately.

Only release tag pushes generate GitHub build attestations for the four packages and `SHA256SUMS`. The signing job checks the files from the build job and must succeed before a draft can be created. Manual builds and pull requests have no signing permissions.

To build on Ubuntu 24.04 with the [build dependencies](../docs/agent-install.md#packages), Python 3.11 or newer and [nFPM](https://nfpm.goreleaser.com/) 2.49.2 and [cargo-about](https://github.com/EmbarkStudios/cargo-about) 0.9.3 on PATH, run these commands from the project root.

```sh
cargo build --locked --release -p othersky
python3 packaging/notices.py > target/DEPENDENCIES.txt
cargo-about generate --locked -c packaging/about.toml packaging/licenses.hbs >> target/DEPENDENCIES.txt
packaging/package.sh
```

Each directory under `target/packages/` contains a Debian package, an RPM, an Arch package, a per-user archive and `SHA256SUMS`. The native packages use the system package manager. The archive includes the same executable and the per-user installer.

Packaging generates `INSTALL.md` from the filenames and hashes in `SHA256SUMS`. The draft uses it for the install commands and checksums. To preview this text without rebuilding, run `python3 packaging/release-notes.py target/packages/0.1.0/SHA256SUMS` with the version you want. Only the tag build includes verification instructions for the attestation.

## Before publishing

Check that the filenames in the [README](../README.md#download-a-release) and [agent guide](../docs/agent-install.md#downloads) match the packages for this version.

1. Run the `gh attestation verify` command from the tag build's `INSTALL.md`, then `sha256sum -c SHA256SUMS` from the version directory.
2. Test each [installation method](../README.md#download-a-release) on a clean virtual desktop. Check that app search finds **Othersky**, the icon appears, `command -v othersky` points to the expected location and `othersky --demo` opens. Check that the archive installs without Cargo.
3. Install over a previous version and check that settings survive. Remove the app and check that the launcher and command disappear.
4. When changing the toolchain or dependencies, check the ELF library requirements against all three dependency lists in [nfpm.yaml](nfpm.yaml). Keep the release notes clear about the CPU and glibc requirements.
