#!/usr/bin/env bash
# Run by .github/workflows/deploy.yml over SSH as the forced command of the key add-deploy-key.sh made: "deploy <commit sha>".
# Moves this checkout to that commit, pulls its image from ghcr.io (CI builds it with thin LTO, like setup.sh), restarts Sen3, and goes back to the previous image if /health fails.
set -euo pipefail

main() {
  read -r action sha extra <<<"${SSH_ORIGINAL_COMMAND:-$*}"
  if [ "${action:-}" != deploy ] || ! [[ "${sha:-}" =~ ^[0-9a-f]{40}$ ]] || [ -n "${extra:-}" ]; then
    echo "Usage: deploy <40-character commit sha>" >&2
    exit 2
  fi

  here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  cd "$here"
  [ -f .env ] || { echo "Run setup.sh once first." >&2; exit 1; }

  # The compose file and scripts follow the commit; the image is what matters, so a failed fetch only warns.
  if GIT_TERMINAL_PROMPT=0 git -C ../.. fetch --quiet origin main; then
    git -C ../.. merge --quiet --ff-only "$sha"
  else
    echo "Could not fetch the repo (save a read-only token: git config credential.helper store, then git pull once). Deploying the image anyway." >&2
  fi

  set_env() {
    if grep -q "^$1=" .env; then sed -i "s|^$1=.*|$1=$2|" .env; else echo "$1=$2" >> .env; fi
  }
  repo="$(grep -m1 '^SEN3_IMAGE_REPO=' .env | cut -d= -f2- || true)"
  previous="$(grep -m1 '^SEN3_IMAGE=' .env | cut -d= -f2- || true)"
  next="${repo:-ghcr.io/itzfeminisce/sen3-observability}:$sha"

  set_env SEN3_IMAGE "$next"
  sudo docker compose pull --quiet sen3
  sudo docker compose up -d --no-build

  if healthy; then
    echo "Deployed $sha"
    # Keep this image and the previous one for a rollback; drop older ones.
    sudo docker image ls --format '{{.Repository}}:{{.Tag}}' "${next%:*}" | grep -vxF -e "$next" -e "${previous:-none}" \
      | xargs -r sudo docker image rm >/dev/null 2>&1 || true
    return 0
  fi

  echo "Sen3 did not report healthy; going back to ${previous:-sen3:local}." >&2
  sudo docker compose logs --tail 40 sen3 >&2 || true
  set_env SEN3_IMAGE "${previous:-sen3:local}"
  sudo docker compose up -d --no-build
  exit 1
}

healthy() {
  for _ in $(seq 1 60); do
    case "$(sudo docker inspect --format '{{.State.Health.Status}}' sen3-sen3-1 2>/dev/null || true)" in
      healthy) return 0 ;;
      unhealthy) return 1 ;;
    esac
    sleep 5
  done
  return 1
}

main "$@"
