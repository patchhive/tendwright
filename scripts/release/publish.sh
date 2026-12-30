#!/usr/bin/env bash
# Copy a tested image to where people install it from, sign it, then move its tags.
#
#   scripts/release/publish.sh <tested image> <destination> <fixed tag> "<moving tags>"
#
# The tested image holds both processor types. Its digest must not change on the way. The
# moving tags change last, so `latest` never names an image that is unsigned or half copied.
#
# With COSIGN_KEY, signs with that key and tells nobody. The rehearsal does this. Without it,
# signs as this GitHub workflow, which adds a permanent entry to a public log.

set -euo pipefail

source="${1:?tested image}"
destination="${2:?destination}"
fixed="${3:?fixed tag}"
moving="${4:?moving tags}"

digest_of() {
  docker buildx imagetools inspect "$1" --format '{{.Manifest.Digest}}'
}

platforms="$(docker buildx imagetools inspect "$source" --format '{{range .Manifest.Manifests}}{{.Platform.OS}}/{{.Platform.Architecture}} {{end}}')"
[[ "$platforms" == "linux/amd64 linux/arm64 " ]] || { echo "publish: $source holds \"$platforms\"" >&2; exit 1; }
digest="$(digest_of "$source")"

if docker buildx imagetools inspect "$destination:$fixed" >/dev/null 2>&1; then
  echo "publish: $destination:$fixed exists already, and this tag never moves" >&2
  exit 1
fi

docker buildx imagetools create --tag "$destination:$fixed" "$source@$digest"
[[ "$(digest_of "$destination:$fixed")" == "$digest" ]] || { echo "publish: the copy differs from the tested image" >&2; exit 1; }

# The two processor types are signed as well, because Docker can report either digest.
if [[ -n "${COSIGN_KEY:-}" ]]; then
  cosign sign --yes --recursive --key "$COSIGN_KEY" --use-signing-config=false --tlog-upload=false "$destination@$digest"
else
  cosign sign --yes --recursive "$destination@$digest"
fi
scripts/release/verify.sh "$destination@$digest"

for tag in $moving; do
  docker buildx imagetools create --tag "$destination:$tag" "$destination@$digest"
  [[ "$(digest_of "$destination:$tag")" == "$digest" ]] || { echo "publish: $tag names another image" >&2; exit 1; }
done
echo "publish: $destination:$fixed is $digest, also as: $moving"
