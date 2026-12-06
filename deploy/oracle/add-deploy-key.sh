#!/usr/bin/env bash
# One time, on the VM: makes the key GitHub Actions uses to deploy, allowed to run deploy.sh and nothing else.
# Run from the cloned repo:  bash deploy/oracle/add-deploy-key.sh <public IP or domain>
set -euo pipefail

host="${1:?Usage: bash deploy/oracle/add-deploy-key.sh <public IP or domain>}"
name="sen3-deploy"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
key="$HOME/.ssh/$name"

mkdir -p "$HOME/.ssh"
chmod 700 "$HOME/.ssh"
if [ ! -f "$key" ]; then
  ssh-keygen -q -t ed25519 -N "" -C "$name" -f "$key"
fi
# restrict: no shell, forwarding or terminal. https://man.openbsd.org/sshd#AUTHORIZED_KEYS_FILE_FORMAT
line="restrict,command=\"bash $here/deploy.sh\" $(cat "$key.pub")"
touch "$HOME/.ssh/authorized_keys"
chmod 600 "$HOME/.ssh/authorized_keys"
grep -qF "$(cut -d' ' -f2 "$key.pub")" "$HOME/.ssh/authorized_keys" || echo "$line" >> "$HOME/.ssh/authorized_keys"

echo
echo "Add these in GitHub: repo > Settings > Secrets and variables > Actions."
echo "Secret  ORACLE_SSH_KEY     = the whole file $key (open it with: cat $key)"
echo "Variable ORACLE_HOST       = $host"
echo "Variable ORACLE_KNOWN_HOSTS = $host $(cut -d' ' -f1,2 /etc/ssh/ssh_host_ed25519_key.pub)"
