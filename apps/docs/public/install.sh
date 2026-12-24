#!/bin/sh
# Sen3 installer: Docker + Caddy + SQLite on one server.
# Usage: curl -fsSL https://sen3.penv.cloud/install.sh | sh
# Run it again to update: it backs up the data first and goes back to the
# version you had if the new one does not start.
set -eu

IMAGE="${SEN3_IMAGE:-ghcr.io/itzfeminisce/sen3:latest}"
DIR="${SEN3_DIR:-$HOME/sen3}"

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

# Prompts read the terminal, so they work under `curl | sh`.
TTY=/dev/tty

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

dc() { ( cd "$DIR" && docker compose "$@" ) </dev/null; }

container() { dc ps -aq sen3 | head -n 1; }

restarts() { docker inspect -f '{{.RestartCount}}' "$1" 2>/dev/null || echo 0; }

answers() { docker exec "$1" /app/rustrak healthcheck </dev/null >/dev/null 2>&1; }

# 0 once Sen3 answers, 1 if it keeps crashing, 2 if it is still starting after
# 10 minutes. Migrations run before the server listens, so slow is not broken.
wait_ready() {
  _i=0
  while [ "$_i" -lt 300 ]; do
    _c="$(container)"
    if [ -n "$_c" ]; then
      _n="$(restarts "$_c")"
      [ "$_n" -lt 3 ] || return 1
      # Twice without a restart between, in case it answers and then crashes.
      if answers "$_c" && sleep 5 && answers "$_c" && [ "$(restarts "$_c")" = "$_n" ]; then return 0; fi
    fi
    sleep 2
    _i=$((_i + 1))
  done
  return 2
}

# The Sen3 image has no shell, so tar comes from the Caddy image that is
# already here. $1 is the container whose /data to use.
in_data() {
  _c="$1"; shift
  docker run --rm --user 0 --volumes-from "$_c" -v "$BACKUPS:/backup" --entrypoint sh caddy:2 -c "$@" </dev/null
}

update() {
  [ -e "$DIR/docker-compose.yml" ] || die "$DIR has a .env but no docker-compose.yml. Restore that file, or move $DIR away to install again."
  # Absolute, or Docker would read it as a volume name.
  BACKUPS="$(cd "$DIR" && pwd)/backups"
  IMAGE="$(dc config --images sen3 | head -n 1)" || die "cannot read $DIR/docker-compose.yml"
  [ -n "$IMAGE" ] || die "$DIR/docker-compose.yml has no sen3 service"

  CID="$(container)"
  OLD=""
  [ -z "$CID" ] || OLD="$(docker inspect -f '{{.Image}}' "$CID")"

  say "Sen3 is already installed in $DIR. Looking for a new version ..."
  dc pull || die "could not download the new version. Nothing was changed."
  NEW="$(docker image inspect -f '{{.Id}}' "$IMAGE")"

  if [ "$OLD" = "$NEW" ]; then
    dc up -d || die "docker compose failed. Check the output above."
    say ""
    say "Sen3 is already up to date."
    return 0
  fi

  # Without a container (after `docker compose down`) make one, not started,
  # to reach the data volume through.
  if [ -z "$CID" ]; then
    dc up --no-start sen3 || die "docker compose failed. Check the output above."
    CID="$(container)"
    # No database yet: an earlier install stopped before its first start.
    if in_data "$CID" '[ ! -e /data/rustrak.db ]'; then
      dc up -d || die "docker compose failed. Check the output above."
      say ""
      say "Sen3 is starting. Open the address you chose earlier and sign in with your admin email."
      return 0
    fi
  fi

  FILE="sen3-$(date +%Y%m%d-%H%M%S).tgz"
  say "Backing up your data to $BACKUPS/$FILE ..."
  ( umask 077 && mkdir -p "$BACKUPS" ) || die "cannot write to $BACKUPS. Nothing was changed."
  # Stopped by hand during the backup, or the connection drops: start it again.
  trap '[ -z "$OLD" ] || docker start "$CID" >/dev/null; exit 1' HUP INT TERM
  dc stop -t 30 sen3 || die "could not stop Sen3. Nothing was changed."
  # Without the copies Sen3 makes of its own database. The note tells it that
  # this backup was made, so that it does not make one more.
  if ! in_data "$CID" "tar czf /backup/$FILE.part --exclude ./backups -C /data . && mv /backup/$FILE.part /backup/$FILE && touch /data/.sen3-backed-up"; then
    rm -f "$BACKUPS/$FILE.part"
    [ -z "$OLD" ] || docker start "$CID" >/dev/null
    die "the backup failed, so Sen3 was not updated. Is the disk full?"
  fi

  trap - HUP INT TERM

  say "Starting the new version ..."
  _state=0
  dc up -d || _state=1
  if [ "$_state" = 0 ]; then wait_ready || _state=$?; fi

  if [ "$_state" = 2 ]; then
    say ""
    say "Sen3 is still starting. A large database can take a while to upgrade."
    say "Follow it with: cd $DIR && docker compose logs -f sen3"
    say "Your data from before the update is in $BACKUPS/$FILE."
    return 0
  fi
  [ "$_state" = 0 ] || roll_back

  # Keep the three newest backups, for 30 days, as Sen3 does with its own.
  # shellcheck disable=SC2012 # names are ours: sen3-<date>.tgz
  ls -1t "$BACKUPS"/sen3-*.tgz | tail -n +4 | while IFS= read -r _f; do rm -f "$_f"; done
  find "$BACKUPS" -name 'sen3-*.tgz' -mtime +29 -exec rm -f {} +

  say ""
  say "Sen3 is updated. Your data from before the update is in $BACKUPS/$FILE."
}

# The new version may have migrated the database, and an older one refuses a
# migrated database, so the data goes back together with the image.
roll_back() {
  say ""
  say "The new version did not start. Its last log lines:"
  dc logs --tail 20 sen3 || true
  [ -n "$OLD" ] || die "Sen3 did not start. Your data from before the update is in $BACKUPS/$FILE."

  say "Going back to the version you had ..."
  dc stop -t 30 sen3 || true
  CID="$(container)"
  if in_data "$CID" "tar tzf /backup/$FILE >/dev/null && find /data -mindepth 1 -maxdepth 1 ! -name backups -exec rm -rf {} + && tar xzf /backup/$FILE -C /data" \
    && docker tag "$OLD" "$IMAGE" && dc up -d && wait_ready; then
    die "the update failed. Sen3 is running the version you had, with your data as it was."
  fi
  die "the update failed and the old version did not come back. Your data is safe in $BACKUPS/$FILE."
}

command -v docker >/dev/null 2>&1 || die "Docker is not installed. See https://docs.docker.com/engine/install/ then run this again."
docker info >/dev/null 2>&1 || die "Docker is installed but this user cannot use it. Start the daemon or add the user to the docker group."
docker compose version >/dev/null 2>&1 || die "Docker Compose v2 is missing. See https://docs.docker.com/compose/install/"

if [ -e "$DIR/.env" ]; then
  update
  exit 0
else
  # Opening it is the test: the file is there even without a terminal.
  ( : <"$TTY" ) 2>/dev/null || die "no terminal for prompts. Run: curl -fsSL https://sen3.penv.cloud/install.sh -o install.sh && sh install.sh"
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
dc pull || die "could not download Sen3. Check the output above, then run this again."
dc up -d || die "docker compose failed. Check the output above."

say ""
say "Sen3 is starting. Open ${SCHEME}://${DOMAIN} and sign in as ${ADMIN_EMAIL}."
say "Your settings are in $DIR/.env. Keep that file private."
say "To update Sen3 later, run this command again."
