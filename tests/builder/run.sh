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
log=$(mktemp)
server_pid=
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
  rm -f "$log"
  if [[ -n "$legacy_state" ]]; then rm -f "$legacy_state"; fi
}
trap cleanup EXIT

legacy_server=${GRIMORIA_BUILDER_LEGACY_SERVER:-}
token=
if [[ -n "$legacy_server" ]]; then
  legacy_state=$(mktemp)
  "$legacy_server" migrate
  legacy_token=$("$legacy_server" setup-token)
  start_server "$legacy_server"
  GRIMORIA_BUILDER_TEST_TOKEN="$legacy_token" node tests/builder/seed-legacy.mjs "$legacy_state"
  stop_server
fi

"$server" migrate
if [[ -z "$legacy_server" ]]; then
  token=$("$server" setup-token)
fi
start_server "$server"

if [[ "${GRIMORIA_BUILDER_PERFORMANCE:-0}" == 1 ]]; then
  GRIMORIA_BUILDER_TEST_TOKEN="$token" node tests/builder/performance.mjs
else
  GRIMORIA_BUILDER_TEST_TOKEN="$token" GRIMORIA_BUILDER_LEGACY_STATE="$legacy_state" node --test \
    tests/builder/builder.test.mjs tests/builder/performance-report.test.mjs
fi
