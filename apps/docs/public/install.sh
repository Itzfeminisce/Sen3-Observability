#!/bin/sh
# Sen3 installer: Docker + Caddy + SQLite on one server.
# Usage: curl -fsSL https://sen3.penv.cloud/install.sh | sh
set -eu

IMAGE="${SEN3_IMAGE:-ghcr.io/itzfeminisce/sen3:latest}"
DIR="${SEN3_DIR:-$HOME/sen3}"

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

# Prompts read the terminal, so they work under `curl | sh`.
TTY=/dev/tty
[ -r "$TTY" ] || die "no terminal for prompts. Run: curl -fsSL https://sen3.penv.cloud/install.sh -o install.sh && sh install.sh"

ask() { # ask VAR "question" [default]
  _def="${3:-}"
  if [ -n "$_def" ]; then printf '%s [%s]: ' "$2" "$_def" >"$TTY"; else printf '%s: ' "$2" >"$TTY"; fi
  IFS= read -r _ans <"$TTY" || _ans=""
  [ -n "$_ans" ] || _ans="$_def"
  eval "$1=\$_ans"
}

ask_secret() { # ask_secret VAR "question"
  printf '%s: ' "$2" >"$TTY"
  trap 'stty echo <"$TTY" 2>/dev/null' EXIT INT TERM
  stty -echo <"$TTY" 2>/dev/null || true
  IFS= read -r _ans <"$TTY" || _ans=""
  stty echo <"$TTY" 2>/dev/null || true
  printf '\n' >"$TTY"
  eval "$1=\$_ans"
}

command -v docker >/dev/null 2>&1 || die "Docker is not installed. See https://docs.docker.com/engine/install/ then run this again."
docker info >/dev/null 2>&1 || die "Docker is installed but this user cannot use it. Start the daemon or add the user to the docker group."
docker compose version >/dev/null 2>&1 || die "Docker Compose v2 is missing. See https://docs.docker.com/compose/install/"

if [ -e "$DIR/.env" ]; then
  say "$DIR/.env exists, reusing it."
else
  ask ADMIN_EMAIL "Admin email"
  [ -n "$ADMIN_EMAIL" ] || die "an admin email is required"
  ask_secret ADMIN_PASSWORD "Admin password (12 characters or more)"
  [ "${#ADMIN_PASSWORD}" -ge 12 ] || die "the admin password needs at least 12 characters"
  ask DOMAIN "Domain pointing at this server (blank for localhost)" "localhost"
  ask_secret LICENSE_KEY "Plus license key (press Enter to skip)"

  NL="$(printf '\n.')"; NL="${NL%.}"
  for _v in "$ADMIN_EMAIL" "$ADMIN_PASSWORD" "$DOMAIN" "$LICENSE_KEY"; do
    case "$_v" in
      *"'"* | *"$NL"*) die "values cannot contain a single quote or a newline" ;;
    esac
  done

  if command -v openssl >/dev/null 2>&1; then
    SESSION_KEY="$(openssl rand -hex 32)"
  else
    SESSION_KEY="$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  fi

  mkdir -p "$DIR"
  umask 077
  {
    printf "SESSION_SECRET_KEY='%s'\n" "$SESSION_KEY"
    printf "CREATE_SUPERUSER='%s:%s'\n" "$ADMIN_EMAIL" "$ADMIN_PASSWORD"
    printf "DOMAIN='%s'\n" "$DOMAIN"
    [ -z "$LICENSE_KEY" ] || printf "SEN3_LICENSE_KEY='%s'\n" "$LICENSE_KEY"
  } >"$DIR/.env"
  umask 022

  if [ "$DOMAIN" = "localhost" ]; then
    SCHEME="http"
    SITE="http://localhost"
  else
    SCHEME="https"
    SITE="{\$DOMAIN}"
  fi

  cat >"$DIR/Caddyfile" <<CADDY
$SITE {
	reverse_proxy sen3:8080
}
CADDY

  cat >"$DIR/docker-compose.yml" <<COMPOSE
services:
  sen3:
    image: ${IMAGE}
    restart: unless-stopped
    env_file: .env
    environment:
      PUBLIC_URL: ${SCHEME}://${DOMAIN}
    volumes:
      - sen3-data:/data
  caddy:
    image: caddy:2
    restart: unless-stopped
    environment:
      DOMAIN: \${DOMAIN}
    ports:
      - "80:80"
      - "443:443"
    volumes:
      - ./Caddyfile:/etc/caddy/Caddyfile:ro
      - caddy-data:/data
    depends_on:
      - sen3
volumes:
  sen3-data:
  caddy-data:
COMPOSE
fi

say "Starting Sen3 in $DIR ..."
( cd "$DIR" && docker compose up -d ) || die "docker compose failed. Check the output above."

say ""
if [ -n "${SCHEME:-}" ]; then
  say "Sen3 is starting. Open ${SCHEME}://${DOMAIN} and sign in as ${ADMIN_EMAIL}."
else
  say "Sen3 is starting. Open the address you chose earlier and sign in with your admin email."
fi
say "Your settings are in $DIR/.env. Keep that file private."
