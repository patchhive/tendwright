#!/usr/bin/env bash
# Publish a tested image to a throwaway registry, exactly as a release does, and check what a
# user would get. Nothing leaves this machine.
#
#   scripts/release/rehearse.sh <image> <fixed tag> "<moving tags>"
#
# scripts/release/join.sh must have run.

set -euo pipefail

image="${1:?image}"
fixed="${2:?fixed tag}"
moving="${3:?moving tags}"
tested="127.0.0.1:5000/$image"
shop="127.0.0.1:5001/patchhive/$image"
work="$(mktemp -d)"
trap 'docker rm --force registry-rehearsal >/dev/null 2>&1 || true; rm -rf "$work"' EXIT

refused() {
  local what="$1"
  shift
  if "$@" >"$work/log" 2>&1; then
    echo "rehearse: $what was accepted" >&2
    exit 1
  fi
  echo "rehearse: $what is refused"
}

mkdir "$work/registry"
scripts/release/registry.sh rehearsal 5001 "$work/registry"
export COSIGN_PASSWORD=""
(cd "$work" && cosign generate-key-pair --output-key-prefix ours && cosign generate-key-pair --output-key-prefix other) 2>/dev/null
export COSIGN_KEY="$work/ours.key" COSIGN_PUBLIC_KEY="$work/ours.pub"

# An unsigned image, and one processor's image alone, must not pass.
docker buildx imagetools create --tag "$shop:unsigned" "$tested:tested"
refused "an unsigned image" scripts/release/verify.sh "$shop:unsigned"
refused "an image for one processor" scripts/release/publish.sh "$tested:amd64" "$shop" "$fixed" "$moving"

scripts/release/publish.sh "$tested:tested" "$shop" "$fixed" "$moving"
scripts/release/verify.sh "$shop:$fixed"
COSIGN_PUBLIC_KEY="$work/other.pub" refused "a signature by someone else" scripts/release/verify.sh "$shop:$fixed"
refused "using a fixed tag twice" scripts/release/publish.sh "$tested:tested" "$shop" "$fixed" "$moving"

# What a user does: pull by name, and get the image for this machine.
for tag in $fixed $moving; do
  docker pull --quiet "$shop:$tag" >/dev/null
done
scripts/check-image.sh "$shop:$fixed"
echo "rehearse: $image $fixed could be released"
