#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 3 ]]; then
  echo "Uso: $0 IMMAGINE VERSIONE REVISIONE" >&2
  exit 2
fi

image=$1
version=$2
revision=$3
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
scratch=$(mktemp -d)
suffix=$(basename "$scratch" | tr '[:upper:]' '[:lower:]' | tr -cd 'a-z0-9')
project="grimoria-smoke-$suffix"
frontend="$project-frontend"
backend="${project}_backend"
override="$scratch/compose.yaml"

password='smoke_$:@/%#? space'
origin=https://grimoria.example
unset GRIMORIA_DB_PASSWORD GRIMORIA_IMAGE GRIMORIA_PUBLIC_ORIGIN
printf "GRIMORIA_DB_PASSWORD='%s'\nGRIMORIA_PUBLIC_ORIGIN=%s\n" "$password" "$origin" > "$scratch/compose.env"
production=(docker compose --project-name "$project" --env-file "$scratch/compose.env" -f "$root/compose.yaml")
compose=("${production[@]}" -f "$override")

cleanup() {
  local result=$?
  if [[ -f $override ]]; then
    if (( result != 0 )); then
      "${compose[@]}" logs --no-color >&2 || true
    fi
    "${compose[@]}" down --volumes >&2 || result=1
    docker network rm "$frontend" >/dev/null || result=1
  fi
  rm -rf -- "$scratch"
  exit "$result"
}
trap cleanup EXIT

"${production[@]}" config --format json | jq -e '
  .services.grimoria.image == "ghcr.io/imjstnickdev/grimoria:latest" and
  .services.migrate.image == .services.grimoria.image and
  ([.services[] | select(has("build"))] | length) == 0 and
  (.services.db.ports // [] | length) == 0 and
  .networks["prod-frontend"].external == true and
  .networks["prod-frontend"].name == "prod-frontend" and
  .networks.backend.internal == true and
  (.services | to_entries | map(select(.value.networks | has("prod-frontend")) | .key)) == ["grimoria"]
' >/dev/null

stable=registry.example.invalid/grimoria:0.2.0
GRIMORIA_IMAGE="$stable" "${production[@]}" config --format json |
  jq -e --arg stable "$stable" '
    .services.grimoria.image == $stable and .services.migrate.image == $stable
  ' >/dev/null

docker image inspect "$image" | jq -e --arg version "$version" --arg revision "$revision" '
  .[0].Config |
  .User == "65532:65532" and
  (.Labels | (.["org.opencontainers.image.source"] | type == "string" and length > 0) and
    .["org.opencontainers.image.version"] == $version and
    .["org.opencontainers.image.revision"] == $revision)
' >/dev/null

docker run --rm --network none \
  --mount "type=bind,src=$root/contracts/compendium/fixtures/multisource.json,dst=/pack.json,readonly" \
  --entrypoint grimoria-compendium "$image" validate /pack.json >/dev/null

docker network create "$frontend" >/dev/null
cat > "$override" <<OVERRIDE
networks:
  prod-frontend:
    name: $frontend
OVERRIDE

export GRIMORIA_IMAGE="$image"
"${compose[@]}" up --detach --wait --wait-timeout 120 --pull missing

app_id=$("${compose[@]}" ps -q grimoria)
db_id=$("${compose[@]}" ps -q db)
migrate_id=$("${compose[@]}" ps -a -q migrate)

docker inspect "$app_id" "$db_id" "$migrate_id" |
  jq -e --arg frontend "$frontend" --arg backend "$backend" --arg password "$password" --arg origin "$origin" '
    (.[0].NetworkSettings.Networks | keys) == ([$backend, $frontend] | sort) and
    (.[1].NetworkSettings.Networks | keys) == [$backend] and
    (.[1].HostConfig.PortBindings // {} | length) == 0 and
    (.[2].NetworkSettings.Networks | keys) == [$backend] and
    .[2].State.Status == "exited" and .[2].State.ExitCode == 0 and
    (.[0].Mounts | any(.Type == "volume" and .Destination == "/var/lib/grimoria/media" and .RW)) and
    (.[0].Config.Env | index("PGPASSWORD=" + $password)) != null and
    (.[0].Config.Env | index("GRIMORIA_PUBLIC_ORIGIN=" + $origin)) != null and
    (.[1].Config.Env | index("POSTGRES_PASSWORD=" + $password)) != null and
    (.[2].Config.Env | index("PGPASSWORD=" + $password)) != null
  ' >/dev/null

get() {
  local path=$1
  shift
  docker run --rm --network "$frontend" --entrypoint curl "$image" \
    --noproxy '*' --fail --silent --show-error --max-time 10 "$@" "http://grimoria:8080$path"
}

get /health/live >/dev/null
get /health/ready >/dev/null
get /api/v1/status | jq -e --arg version "$version" --arg revision "$revision" '
  .protocolVersion == 1 and
  (.correlationId | type == "string" and length > 0) and
  .release.version == $version and .release.revision == $revision
' >/dev/null

bundle=$(get / | sed -nE 's/.*src="(\/assets\/[^"]+\.js)".*/\1/p')
if [[ -z $bundle ]]; then
  echo "Bundle JavaScript assente dalla home di Grimoria" >&2
  exit 1
fi
content_type=$(get "$bundle" --output /dev/null --write-out '%{content_type}')
if [[ $content_type != *javascript* ]]; then
  echo "Tipo di contenuto inatteso per $bundle ($content_type)" >&2
  exit 1
fi

get /manifest.webmanifest | jq -e '.name == "Grimoria" and .start_url == "/" and .display == "standalone"' >/dev/null
worker=$(get /sw.js)
if [[ $worker != *grimoria-shell-* || $worker != *"$bundle"* ]]; then
  echo "Il service worker non include il bundle JavaScript servito dalla home" >&2
  exit 1
fi

query() {
  "${compose[@]}" exec -T db psql -v ON_ERROR_STOP=1 -At -U grimoria -d grimoria -c "$1"
}

expected_migrations=$(
  for migration in "$root"/crates/storage/migrations/*.sql; do
    if [[ $migration == *.down.sql ]]; then
      continue
    fi
    filename=${migration##*/}
    migration_version=${filename%%_*}
    checksum=$(sha384sum "$migration")
    printf '%d|t|%s\n' "$((10#$migration_version))" "${checksum%% *}"
  done | sort -t '|' -k1,1n
)
installed_migrations=$(query "SELECT version, success, encode(checksum, 'hex') FROM public._sqlx_migrations ORDER BY version")
if [[ -z $expected_migrations || $installed_migrations != "$expected_migrations" ]]; then
  echo "Le migrazioni installate non corrispondono ai file SQL del checkout" >&2
  exit 1
fi

get /api/v1/setup | jq -e '.required == true' >/dev/null
token=$("${compose[@]}" exec -T grimoria grimoria-server setup-token)
if [[ ! $token =~ ^[0-9a-f]{64}$ ]]; then
  echo "Il comando di setup non ha restituito un token valido" >&2
  exit 1
fi
setup_body=$(jq -nc --arg token "$token" '{
  token: $token,
  username: "smoke-owner",
  name: "Owner di collaudo",
  password: "synthetic-smoke-password"
}')
rejected_status=$(get /api/v1/setup --no-fail --output /dev/null --write-out '%{http_code}' \
  --header "Host: ${origin#https://}" --header 'Origin: https://unrelated.example' \
  --header 'Content-Type: application/json' --data "$setup_body")
if [[ $rejected_status != 403 ]]; then
  echo "Il setup da un'origine diversa deve rispondere con HTTP 403" >&2
  exit 1
fi
setup_headers=$(get /api/v1/setup --dump-header - --output /dev/null \
  --header "Host: ${origin#https://}" --header "Origin: $origin" \
  --header 'Content-Type: application/json' --data "$setup_body")
if ! grep -Eq '^HTTP/1\.[01] 201 ' <<< "$setup_headers"; then
  echo "Il setup dell'Owner deve rispondere con HTTP 201" >&2
  exit 1
fi
cookie_header=$(tr -d '\r' <<< "$setup_headers" | sed -nE 's/^[Ss]et-[Cc]ookie: (.*)/\1/p')
if [[ $cookie_header != __Host-grimoria_session=?*';'* || $cookie_header != *'; Secure'* ||
      $cookie_header != *'; HttpOnly'* || $cookie_header != *'; SameSite=Strict'* ||
      $cookie_header != *'; Path=/'* ]]; then
  echo "Il setup non ha emesso il cookie di sessione HTTPS previsto" >&2
  exit 1
fi
session_cookie=${cookie_header%%;*}
get /api/v1/setup | jq -e '.required == false' >/dev/null
if "${compose[@]}" exec -T grimoria grimoria-server setup-token >/dev/null 2>&1; then
  echo "Il comando di setup deve rifiutare un secondo bootstrap" >&2
  exit 1
fi

check_owner_session() {
  get /api/v1/auth/me --header "Cookie: $session_cookie" |
    jq -e '.username == "smoke-owner" and .role == "owner"' >/dev/null
  get /api/v1/auth/me --header "Cookie: $session_cookie" --dump-header - --output /dev/null |
    tr -d '\r' | grep -Fix 'cache-control: private, no-store' >/dev/null
}

check_owner_session

campaign=$(get /api/v1/campaigns --header "Host: ${origin#https://}" --header "Origin: $origin" \
  --header "Cookie: $session_cookie" --header 'Content-Type: application/json' \
  --data '{"name":"Collaudo media"}' | jq -er .id)
video="$root/tools/studio-probe/assets/probe.mp4"
video_size=$(wc -c < "$video" | tr -d '[:space:]')
video_path="/api/v1/campaigns/$campaign/assets"
clip=$(docker run --rm -i --network "$frontend" --entrypoint curl "$image" \
  --noproxy '*' --fail --silent --show-error --max-time 10 --request PUT \
  --header "Host: ${origin#https://}" --header "Origin: $origin" --header "Cookie: $session_cookie" \
  --header 'Content-Type: application/octet-stream' --header 'X-Grimoria-Filename: collaudo.mp4' \
  --header "X-Grimoria-Size: $video_size" --data-binary @- "http://grimoria:8080$video_path/video" < "$video" |
  jq -er 'select(.durationMs > 0 and .audience == "private") | .id')
clip_path="$video_path/$clip/content"
check_video() {
  get "$clip_path" --header "Cookie: $session_cookie" | cmp - "$video"
  get "$clip_path" --header "Cookie: $session_cookie" --header 'Range: bytes=17-24' |
    cmp - <(dd if="$video" bs=1 skip=17 count=8 status=none)
}
check_video

await_healthy() {
  local attempt
  for ((attempt = 0; attempt < 30; attempt++)); do
    if docker inspect "$@" | jq -e 'all(.[]; .State.Health.Status == "healthy")' >/dev/null; then
      return
    fi
    sleep 1
  done
  echo "I servizi non sono tornati healthy dopo il riavvio" >&2
  return 1
}

query "CREATE TABLE grimoria.smoke_restart (marker text); INSERT INTO grimoria.smoke_restart VALUES ('persisted');"
history_query='SELECT version, success, checksum, installed_on FROM public._sqlx_migrations ORDER BY version'
history_before=$(query "$history_query")

for ((restart = 1; restart <= 5; restart++)); do
  "${compose[@]}" restart
  if [[ $(timeout 20s docker wait "$migrate_id") != 0 ]]; then
    echo "La migrazione è fallita dopo il riavvio $restart" >&2
    exit 1
  fi
  await_healthy "$db_id" "$app_id"
  get /health/ready >/dev/null
done

"${compose[@]}" restart grimoria
await_healthy "$app_id"
get /health/ready >/dev/null
[[ $(query 'SELECT marker FROM grimoria.smoke_restart') == persisted ]]
[[ $(query "$history_query") == "$history_before" ]]

"${compose[@]}" up --detach --force-recreate --no-deps --wait --wait-timeout 60 grimoria
check_video

check_owner_session

if auth_error=$("${compose[@]}" run --rm --no-deps --entrypoint timeout \
    -e PGPASSWORD=invalid-smoke-password migrate 3s grimoria-server migrate 2>&1) ||
    [[ $auth_error != *'"28P01"'* ]]; then
  echo "Le credenziali errate devono far fallire subito il migratore" >&2
  echo "$auth_error" >&2
  exit 1
fi

"${compose[@]}" stop db
get /health/live >/dev/null
ready_status=$(get /health/ready --no-fail --output /dev/null --write-out '%{http_code}')
if [[ $ready_status != 503 ]]; then
  echo "Readiness inattesa senza PostgreSQL (HTTP $ready_status)" >&2
  exit 1
fi

echo "Immagine $image e topologia Compose verificate"
