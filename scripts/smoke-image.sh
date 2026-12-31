#!/usr/bin/env bash
# Start a built image the way a user would, and check what a user needs from it.
#
#   scripts/smoke-image.sh <image> <api path of its main product>
#   scripts/smoke-image.sh ghcr.io/patchhive/mergekeeper:local /api/products/merge-keeper
#   scripts/smoke-image.sh ghcr.io/patchhive/tendwright:local /api

set -euo pipefail

image="${1:?image}"
api="${2:?api path}"
name="patchhive-smoke-$$"

cleanup() {
  docker rm --force "$name" >/dev/null 2>&1 || true
  docker volume rm "$name" >/dev/null 2>&1 || true
}
trap cleanup EXIT

fail() {
  echo "smoke: $*" >&2
  docker logs "$name" >&2 || true
  exit 1
}

start() {
  docker rm --force "$name" >/dev/null 2>&1 || true
  docker run --detach --name "$name" --publish 127.0.0.1::8100 \
    --volume "$name:/var/lib/patchhive" --cap-drop ALL --read-only --tmpfs /tmp \
    --security-opt no-new-privileges "$image" >/dev/null
  base="http://$(docker port "$name" 8100/tcp | head -1)"
  for _ in $(seq 60); do
    [[ "$(docker inspect --format '{{.State.Health.Status}}' "$name")" == healthy ]] && return
    sleep 0.5
  done
  fail "never became healthy"
}

status() {
  curl --silent --noproxy 127.0.0.1 --output /dev/null --write-out '%{http_code}' "$@"
}

expect() {
  local want="$1" what="$2" got
  shift 2
  got="$(status "$@")"
  [[ "$got" == "$want" ]] || fail "$what: expected $want, got $got"
}

start
expect 200 "front page" "$base/"
page="$(curl --silent --noproxy 127.0.0.1 "$base/")"
script="$(grep -oE '/assets/[^"]+\.js' <<<"$page" | head -1)"
[[ -n "$script" ]] || fail "front page loads no script"
expect 200 "page script" "$base$script"
expect 404 "missing asset" "$base/assets/missing.js"

expect 403 "first key without the setup code" --request POST "$base$api/auth/generate-key"
expect 403 "first key with a wrong code" --request POST \
  --header 'X-PatchHive-Setup-Code: 00000000000000000000' "$base$api/auth/generate-key"
code="$(docker logs "$name" 2>&1 | grep -oE 'setup code [0-9a-f]{20}' | head -1 | cut -d' ' -f3)"
[[ -n "$code" ]] || fail "no setup code in the log"
key="$(curl --silent --noproxy 127.0.0.1 --request POST \
  --header "X-PatchHive-Setup-Code: $code" "$base$api/auth/generate-key" \
  | sed -n 's/.*"api_key":"\([^"]*\)".*/\1/p')"
[[ -n "$key" ]] || fail "the setup code did not create a key"
expect 200 "sign in" --header 'Content-Type: application/json' \
  --data "{\"api_key\":\"$key\"}" "$base$api/auth/login"

if [[ "$api" == /api ]]; then
  expect 200 "HiveCore with the suite key" --header "X-API-Key: $key" \
    "$base/api/products/hive-core/settings"
  expect 200 "another product with the suite key" --header "X-API-Key: $key" \
    "$base/api/products/merge-keeper/runs"
  # A page holds a session instead of the key.
  cookie="$(curl --silent --noproxy 127.0.0.1 --output /dev/null --dump-header - \
    --header 'Content-Type: application/json' --data "{\"api_key\":\"$key\"}" "$base/api/auth/login" \
    | sed -n 's/^[Ss]et-[Cc]ookie: \([^;]*\).*/\1/p')"
  expect 200 "a product with the session" --header "Cookie: $cookie" --header 'X-Tendwright-Session: 1' \
    "$base/api/products/merge-keeper/runs"
  expect 401 "the session from another site" --header "Cookie: $cookie" "$base/api/products/merge-keeper/runs"
  expect 200 "HiveCore's control page" "$base/control/"
fi

# An update replaces the container and keeps the volume.
start
expect 200 "sign in after an update" --header 'Content-Type: application/json' \
  --data "{\"api_key\":\"$key\"}" "$base$api/auth/login"

started="$SECONDS"
docker stop "$name" >/dev/null
((SECONDS - started < 10)) || fail "did not stop by itself"
echo "smoke: $image is good"
