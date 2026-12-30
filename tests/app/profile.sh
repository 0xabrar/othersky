#!/bin/bash
# A separate target keeps the local-only test binary out of target/release.
set -eu
cargo build --locked --offline -j 3 --release -p othersky --target-dir "${PROFILE_TARGET:-target/app-profile}" \
  --config profile.release.package.othersky-engine.debug-assertions=true \
  --config profile.release.package.othersky-account.debug-assertions=true \
  --config profile.release.package.othersky-planner.debug-assertions=true \
  --config profile.release.package.othersky-link.debug-assertions=true
