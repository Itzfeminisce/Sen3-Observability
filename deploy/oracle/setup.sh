#!/usr/bin/env bash
# Starts Sen3 on the VM that already runs Kosmos (kosmos-studio deploy/oracle). Kosmos's Caddy serves it at https://sen3.<Kosmos domain>.
# Run from the cloned repo:  bash deploy/oracle/setup.sh <public IP or Kosmos domain>
# Run again to update; .env values are kept.
set -euo pipefail

target="${1:-}"
if [ -z "$target" ]; then
  echo "Usage: bash deploy/oracle/setup.sh <public IP or Kosmos domain>" >&2
  exit 1
fi
if [[ "$target" =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  domain="sen3.${target//./-}.sslip.io"
else
  domain="sen3.$target"
fi

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$here"

if ! sudo docker network inspect kosmos-studio_default >/dev/null 2>&1; then
  echo "Start Kosmos first (kosmos-studio deploy/oracle/setup.sh): Sen3 joins its network." >&2
  exit 1
fi

touch .env
chmod 600 .env
set_env() {
  if grep -q "^$1=" .env; then
    sed -i "s|^$1=.*|$1=$2|" .env
  else
    echo "$1=$2" >> .env
  fi
}
set_env PUBLIC_URL "https://$domain"
set_env SSL_PROXY true
set_env RUSTRAK_TELEMETRY off
# Written once and never printed: a new key would sign everyone out.
if ! grep -q "^SESSION_SECRET_KEY=." .env; then
  set_env SESSION_SECRET_KEY "$(openssl rand -hex 32)"
fi
# First run only: the admin account. The password is read silently and removed from .env once Sen3 has created it.
first_run=false
if ! sudo docker volume inspect sen3_sen3-data >/dev/null 2>&1; then
  first_run=true
  read -rp "Sen3 admin email: " email
  read -rsp "Sen3 admin password (8+ characters, no spaces or quotes): " password
  echo
  sed -i '/^CREATE_SUPERUSER=/d' .env
  printf 'CREATE_SUPERUSER=%s:%s\n' "$email" "$password" >> .env
  unset password
fi

echo "Building Sen3. The first build takes 20 to 40 minutes on 2 cores."
sudo docker compose up -d --build

echo "Waiting for Sen3..."
for _ in $(seq 1 60); do
  if curl -fsS -o /dev/null "https://$domain/health" 2>/dev/null; then
    break
  fi
  sleep 5
done
if [ "$first_run" = true ]; then
  sed -i '/^CREATE_SUPERUSER=/d' .env
fi
if curl -fsS -o /dev/null "https://$domain/health"; then
  echo "Sen3 is up: https://$domain"
else
  echo "Sen3 is not answering yet at https://$domain. Check: sudo docker compose -f $here/compose.yaml logs --tail 50" >&2
  exit 1
fi
