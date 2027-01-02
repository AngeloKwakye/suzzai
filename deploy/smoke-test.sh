#!/bin/sh
# Starts the self-hosted stack from an empty database and checks that it works.
# Pass the names of example applications to test them too: express, laravel.
# Uses its own project name, so it never touches an existing installation.
set -eu
cd "$(dirname "$0")/.."

export POSTGRES_PASSWORD=smoketest
export SUZZAI_ENCRYPTION_KEY=00000000000000000000000000000000000000000000000000000000000000ff
export SUZZAI_BIND=127.0.0.1 SUZZAI_PORT="${SMOKE_PORT:-18080}"
# verify.mjs plays the mail server.
export SUZZAI_SMTP_URL="smtp://host.docker.internal:${SMOKE_MAIL_PORT:-18025}"
export SUZZAI_MAIL_FROM="suzzai <alerts@example.com>"
base="http://127.0.0.1:$SUZZAI_PORT"
compose() { docker compose --env-file /dev/null -p suzzai-smoke -f compose.yml "$@"; }
cleanup() {
  status=$?
  [ "$status" -eq 0 ] || compose logs --tail 50
  compose down --volumes >/dev/null 2>&1
  exit "$status"
}
trap cleanup EXIT

compose up --build --detach --wait --wait-timeout 90 server worker

curl -fsS "$base/api/v1/health/ready" | grep -q '"status":"ok"'
# A new installation asks the first visitor to create an account.
curl -fsS -o /dev/null -w '%{redirect_url}' "$base/" | grep -q '/register$'
page=$(curl -fsS "$base/status")
echo "$page" | grep -q '"component":"Status"'
script=$(echo "$page" | grep -o '/assets/index-[^"]*\.js' | head -1)
curl -fsS "$base$script" >/dev/null

MAIL_PORT="${SMOKE_MAIL_PORT:-18025}" node examples/verify.mjs "$base" "$@"

# Losing the database must make the server unready, not crash it.
compose stop postgres >/dev/null
[ "$(curl -s -o /dev/null -w '%{http_code}' "$base/api/v1/health/ready")" = 503 ]
curl -fsS "$base/api/v1/health/live" >/dev/null
compose start --wait postgres >/dev/null
curl -fsS "$base/api/v1/health/ready" >/dev/null

echo "smoke test passed"
