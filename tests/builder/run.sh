#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
: "${DATABASE_URL:?Imposta DATABASE_URL su un database PostgreSQL vuoto dedicato ai test}"

server=${GRIMORIA_BUILDER_SERVER:-${CARGO_TARGET_DIR:-target}/debug/grimoria-server}
port=${GRIMORIA_BUILDER_TEST_PORT:-18081}
export GRIMORIA_BIND="127.0.0.1:$port"
export GRIMORIA_PUBLIC_ORIGIN="http://$GRIMORIA_BIND"
export GRIMORIA_WEB_DIR="${GRIMORIA_BUILDER_WEB_DIR:-apps/web/dist}"

test -s "$GRIMORIA_WEB_DIR/index.html"
log=${GRIMORIA_BUILDER_SERVER_LOG:-$(mktemp)}
: > "$log"
server_pid=
state_dir=$(mktemp -d)
legacy_state=

stop_server() {
  if [[ -n "$server_pid" ]]; then
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" || true
    server_pid=
  fi
}

start_server() {
  "$1" serve >>"$log" 2>&1 &
  server_pid=$!
  curl --noproxy '*' --fail --silent --show-error --retry 20 --retry-all-errors \
    --retry-delay 1 --retry-max-time 30 --max-time 2 --output /dev/null \
    "$GRIMORIA_PUBLIC_ORIGIN/health/ready"
  kill -0 "$server_pid"
}

cleanup() {
  local result=$?
  stop_server
  if (( result != 0 )); then
    cat "$log" >&2
  fi
  if [[ -z "${GRIMORIA_BUILDER_SERVER_LOG:-}" ]]; then rm -f "$log"; fi
  rm -r -- "$state_dir"
}
trap cleanup EXIT

seed_release() {
  local release_server=$1 release_web=$2 version=$3 release_token= state="$state_dir/$3.json"
  "$release_server" migrate
  if [[ -z "$legacy_state" ]]; then
    release_token=$("$release_server" setup-token)
  fi
  GRIMORIA_WEB_DIR="$release_web" start_server "$release_server"
  GRIMORIA_BUILDER_TEST_TOKEN="$release_token" GRIMORIA_BUILDER_LEGACY_STATE="$legacy_state" \
    node tests/builder/seed-legacy.mjs "$state" "$version"
  stop_server
  legacy_state=$state
}

if [[ -n "${GRIMORIA_BUILDER_LEGACY_SERVER:-}" ]]; then
  seed_release "$GRIMORIA_BUILDER_LEGACY_SERVER" "${GRIMORIA_BUILDER_LEGACY_WEB_DIR:-$GRIMORIA_WEB_DIR}" 0.4.0
fi
if [[ -n "${GRIMORIA_BUILDER_V041_SERVER:-}" ]]; then
  seed_release "$GRIMORIA_BUILDER_V041_SERVER" "${GRIMORIA_BUILDER_V041_WEB_DIR:-$GRIMORIA_WEB_DIR}" 0.4.1
fi
if [[ -n "${GRIMORIA_BUILDER_V042_SERVER:-}" ]]; then
  seed_release "$GRIMORIA_BUILDER_V042_SERVER" "${GRIMORIA_BUILDER_V042_WEB_DIR:-$GRIMORIA_WEB_DIR}" 0.4.2
fi

"$server" migrate
token=
if [[ -z "$legacy_state" ]]; then
  token=$("$server" setup-token)
fi
start_server "$server"

if [[ "${GRIMORIA_BUILDER_PERFORMANCE:-0}" == 1 ]]; then
  GRIMORIA_BUILDER_TEST_TOKEN="$token" node tests/builder/performance.mjs
else
  GRIMORIA_BUILDER_TEST_TOKEN="$token" GRIMORIA_BUILDER_LEGACY_STATE="$legacy_state" node --test \
    tests/builder/builder.test.mjs tests/builder/performance-report.test.mjs
fi
