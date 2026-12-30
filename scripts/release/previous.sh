#!/usr/bin/env bash
# Get the version that a release replaces, as the local image patchhive-previous.
#
#   scripts/release/previous.sh <image> <commit or tag> <true if the image has been published>
#
# Once an image is published, this is the one that people have. Before that, it is built from
# the older source.

set -euo pipefail

image="${1:?image}"
ref="${2:?commit or tag}"
published="${3:?true or false}"
shop="ghcr.io/patchhive/$image"

if [[ "$published" == true ]] && docker pull "$shop:latest"; then
  docker tag "$shop:latest" patchhive-previous
  exit
fi

source="$(mktemp -d)"
trap 'git worktree remove --force "$source"' EXIT
git worktree add --detach "$source" "$ref"
(cd "$source" && docker buildx bake --file docker/bake.hcl --load --set "$image.tags=patchhive-previous" "$image")
