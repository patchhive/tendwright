#!/usr/bin/env bash
# Start a throwaway image registry that only this machine can reach.
#
#   scripts/release/registry.sh <name> <port> <folder>

set -euo pipefail

name="${1:?name}"
port="${2:?port}"
folder="$(realpath "${3:?folder}")"

docker run --detach --name "registry-$name" --user "$(id -u):$(id -g)" \
  --publish "127.0.0.1:$port:5000" --volume "$folder:/var/lib/registry" \
  registry:3@sha256:b16f50434f3fc0f545c4b340b166b0d80f229c027859729bff1407396d006586 >/dev/null
for _ in $(seq 40); do
  curl --silent --fail --noproxy 127.0.0.1 "http://127.0.0.1:$port/v2/" >/dev/null && exit
  sleep 0.25
done
echo "registry: $name never answered" >&2
exit 1
