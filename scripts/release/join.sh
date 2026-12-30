#!/usr/bin/env bash
# Serve the two tested builds of an image from a registry on this machine, joined as one.
#
#   scripts/release/join.sh <folder with *.tar> <image>
#
# The result is 127.0.0.1:5000/<image>:tested.

set -euo pipefail

folder="${1:?folder}"
image="${2:?image}"

# Registry storage is named by content, so the two folders fit together.
mkdir -p "$folder/registry"
for build in "$folder"/*.tar; do tar --extract --file "$build" --directory "$folder/registry"; done
scripts/release/registry.sh tested 5000 "$folder/registry"
docker buildx imagetools create --tag "127.0.0.1:5000/$image:tested" \
  "127.0.0.1:5000/$image:amd64" "127.0.0.1:5000/$image:arm64"
