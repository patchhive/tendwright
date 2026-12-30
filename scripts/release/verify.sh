#!/usr/bin/env bash
# Check that an image was signed by this repository's release workflow.
#
#   scripts/release/verify.sh <image>
#
# With COSIGN_PUBLIC_KEY, checks a rehearsal's signature instead.

set -euo pipefail

image="${1:?image}"

if [[ -n "${COSIGN_PUBLIC_KEY:-}" ]]; then
  cosign verify --key "$COSIGN_PUBLIC_KEY" --insecure-ignore-tlog "$image" >/dev/null
else
  cosign verify \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com \
    --certificate-identity-regexp '^https://github\.com/patchhive/tendwright/\.github/workflows/release\.yml@refs/(heads/main|tags/.+)$' \
    "$image" >/dev/null
fi
echo "verify: $image is signed"
