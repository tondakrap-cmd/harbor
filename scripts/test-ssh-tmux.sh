#!/usr/bin/env bash
# A private sshd only inside each test container; no published port or host service changes.
set -euo pipefail
source "$(dirname "$0")/package-test.sh"
run_package_test ssh-tmux.log '
      if [[ "$ID" == ubuntu ]]; then
        apt-get update
        apt-get install -y --no-install-recommends python3 passwd openssh-server openssh-client tmux "$TUI"
      else
        dnf install -y python3 shadow-utils openssh-server openssh-clients tmux "$TUI"
      fi
      test ! -e /usr/bin/harbor
      check_installed harbor-tui "$RELEASE"
      test "$(harbor-tui --version)" = "harbor-tui $HARBOR_VERSION"
      # Unlock only the disposable container account; password login remains disabled.
      # The random password travels through stdin and is never printed or passed as an argument.
      python3 -c "import secrets; print(\"root:\" + secrets.token_urlsafe(32))" | chpasswd
      mkdir -p /tmp/harbor-ssh /run/sshd /root/.ssh
      chmod 700 /tmp/harbor-ssh
      chmod 700 /root/.ssh
      ssh-keygen -A
      ssh-keygen -q -t ed25519 -N "" -f /tmp/harbor-ssh/client
      cp /tmp/harbor-ssh/client.pub /root/.ssh/authorized_keys
      chmod 600 /root/.ssh/authorized_keys
      read -r keytype keydata comment </etc/ssh/ssh_host_ed25519_key.pub
      printf "[127.0.0.1]:2222 %s %s\n" "$keytype" "$keydata" > /tmp/harbor-ssh/known_hosts
      printf "%s\n" "ListenAddress 127.0.0.1" "Port 2222" "PidFile /tmp/harbor-ssh/server.pid" "HostKey /etc/ssh/ssh_host_ed25519_key" "AuthorizedKeysFile /root/.ssh/authorized_keys" "PermitRootLogin prohibit-password" "PasswordAuthentication no" "KbdInteractiveAuthentication no" "UsePAM no" "LogLevel ERROR" > /tmp/harbor-ssh/server.conf
      /usr/sbin/sshd -D -f /tmp/harbor-ssh/server.conf >/tmp/harbor-ssh/server.log 2>&1 &
      server_pid=$!
      trap "kill $server_pid 2>/dev/null || true" EXIT
      sleep 1
      kill -0 "$server_pid"
      env -u DISPLAY -u WAYLAND_DISPLAY python3 /tests/test-ssh-tmux.py
      echo "PASS TUI-only installation, local tmux, SSH PTY, tmux over SSH, resize and terminal cleanup"
' "$@"
