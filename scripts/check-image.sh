#!/usr/bin/env bash
# Run every check that fits the products in a built image.
#
#   scripts/check-image.sh <image>

set -euo pipefail

image="${1:?image}"

# The image itself says which product it holds. Tendwright says "all".
product="$(docker inspect --format '{{range .Config.Env}}{{println .}}{{end}}' "$image" | sed -n 's/^PATCHHIVE_PRODUCTS=//p')"
[[ -n "$product" ]] || { echo "$image does not say which product it holds" >&2; exit 1; }
api="/api/products/$product"
if [[ "$product" == all ]]; then api=/api; fi

scripts/smoke-image.sh "$image" "$api"
node scripts/release-test/main-jobs.mjs "$image" "$product"
case "$product" in
  all | refactor-scout | repo-reaper | signal-hive) node scripts/release-test/opt-outs.mjs "$image" "$product" ;;
esac
case "$product" in
  all | repo-reaper)
    node scripts/release-test/forks.mjs "$image"
    node scripts/release-test/reaper-alone.mjs "$image"
    ;;
esac
case "$product" in
  all | refactor-scout) node scripts/release-test/scan-locations.mjs "$image" ;;
esac
case "$product" in
  all) node scripts/release-test/hive-core.mjs "$image" ;;
esac
