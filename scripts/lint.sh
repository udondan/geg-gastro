#!/usr/bin/env bash
# Runs rustfmt and clippy like CI: `cargo fmt --check` and clippy with
# `-D warnings`, once without features and once with `--all-features`. Uses
# scripts/cargo.sh so the stable toolchain of rustup is first in PATH.
set -euo pipefail

cargo="$(dirname "$0")/cargo.sh"

"$cargo" fmt --all -- --check
"$cargo" clippy --workspace --all-targets -- -D warnings
"$cargo" clippy --workspace --all-targets --all-features -- -D warnings
