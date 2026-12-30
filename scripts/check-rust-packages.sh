#!/usr/bin/env bash
set -euo pipefail

# All monorepo Rust packages belong to the root workspace. Standalone export
# lockfiles are release artifacts and are deliberately not CI inputs here.

echo "::group::cargo fmt --all"
cargo fmt --all -- --check
echo "::endgroup::"

echo "::group::cargo clippy --workspace"
cargo clippy --locked --workspace --all-targets -- -D warnings
echo "::endgroup::"

# The workspace check above compiles the suite. A product image compiles one product.
echo "::group::cargo clippy, single-product build"
cargo clippy --locked -p patchhive-backend --all-targets \
  --no-default-features --features merge-keeper -- -D warnings
echo "::endgroup::"

echo "::group::cargo test --workspace"
cargo test --locked --workspace --all-targets
echo "::endgroup::"
