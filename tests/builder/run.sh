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
"$server" migrate
token=$("$server" setup-token)
log=$(mktemp)
"$server" serve >"$log" 2>&1 &
server_pid=$!
cleanup() {
  local result=$?
  kill "$server_pid" 2>/dev/null || true
  wait "$server_pid" || true
  if (( result != 0 )); then
    cat "$log" >&2
  fi
  rm -f "$log"
}
trap cleanup EXIT

curl --noproxy '*' --fail --silent --show-error --retry 20 --retry-all-errors \
  --retry-delay 1 --retry-max-time 30 --max-time 2 --output /dev/null \
  "$GRIMORIA_PUBLIC_ORIGIN/health/ready"
kill -0 "$server_pid"

GRIMORIA_BUILDER_TEST_TOKEN="$token" node --test tests/builder/builder.test.mjs
