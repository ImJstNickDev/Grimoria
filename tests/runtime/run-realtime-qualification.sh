#!/usr/bin/env bash
set -euo pipefail
umask 077

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
: "${DATABASE_URL:?Impostare un database PostgreSQL vuoto dedicato alla prova}"
: "${GRIMORIA_QA_OUT:?Impostare la directory delle evidenze}"
server=${GRIMORIA_QA_SERVER:-${CARGO_TARGET_DIR:-target}/release/grimoria-server}
port=${GRIMORIA_QA_PORT:-18512}
export GRIMORIA_BIND="127.0.0.1:$port"
export GRIMORIA_PUBLIC_ORIGIN="http://$GRIMORIA_BIND"
export GRIMORIA_WEB_DIR="${GRIMORIA_QA_WEB_DIR:-apps/web/dist}"
export GRIMORIA_RUNTIME_TIMING=1

test -x "$server"
test -s "$GRIMORIA_WEB_DIR/index.html"
mkdir -- "$GRIMORIA_QA_OUT"
[[ -z $(ss -ltnH "sport = :$port") ]]
cat /proc/loadavg /proc/pressure/{cpu,io,memory} > "$GRIMORIA_QA_OUT/host-start.log"
sha256sum "$server" "$GRIMORIA_WEB_DIR/index.html" tests/runtime/realtime-timing.mjs > "$GRIMORIA_QA_OUT/input.sha256"

"$server" migrate
GRIMORIA_BUILDER_TEST_TOKEN=$("$server" setup-token)
export GRIMORIA_BUILDER_TEST_TOKEN
"$server" serve > "$GRIMORIA_QA_OUT/server.log" 2>&1 &
server_pid=$!
cleanup() {
  local status=$?
  kill "$server_pid" 2>/dev/null || true
  wait "$server_pid" || true
  cat /proc/loadavg /proc/pressure/{cpu,io,memory} > "$GRIMORIA_QA_OUT/host-end.log"
  if (( status != 0 )); then tail -n 40 -- "$GRIMORIA_QA_OUT/server.log" >&2; fi
  return "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
curl --noproxy '*' --fail --silent --show-error --retry 20 --retry-all-errors \
  --retry-delay 1 --max-time 2 --output /dev/null "$GRIMORIA_PUBLIC_ORIGIN/health/ready"
kill -0 "$server_pid"

node tests/runtime/realtime-timing.mjs "$@" | tee "$GRIMORIA_QA_OUT/benchmark.log"
