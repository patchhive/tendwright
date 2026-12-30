#!/usr/bin/env bash
# Build the backend of a product the way its exported repository would: outside the workspace,
# with its own copy of the shared crates and its own lockfile.

set -euo pipefail

PRODUCT_NAME="${1:?Usage: $0 <product-name>}"
ROOT_DIR="$(git rev-parse --show-toplevel)"

EXPORT="$(mktemp -d /tmp/patchhive-export-check-XXXXXX)"
trap 'rm -rf "$EXPORT"' EXIT

rsync -a --exclude target/ --exclude node_modules/ "$ROOT_DIR/products/$PRODUCT_NAME/" "$EXPORT/"
PATCHHIVE_SOURCE_ROOT="$ROOT_DIR" \
  "$ROOT_DIR/scripts/prepare-standalone-product.sh" "$EXPORT" "$PRODUCT_NAME"
"$ROOT_DIR/scripts/refresh-product-lockfile.sh" "$PRODUCT_NAME" --output "$EXPORT/backend/Cargo.lock"
cargo check --locked --manifest-path "$EXPORT/backend/Cargo.toml"
echo "The export of $PRODUCT_NAME builds."
