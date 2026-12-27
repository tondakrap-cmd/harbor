#!/usr/bin/env bash
# Ubuntu 24.04: sudo apt install mariadb-server-core mariadb-client-core tmux python3
# Run as the developer, not root. No system MariaDB service or client config is used.
set -euo pipefail
umask 077
cd -P "$(dirname "$0")/.."
dir="$PWD/.test-data/dev-db"
data="$dir/data"
socket="$dir/mariadb.sock"
pid="$dir/mariadb.pid"
admin=$(id -un)
session="harbor-dev-db-$(cksum <<<"$dir" | cut -d' ' -f1)"
tmux_cmd=(tmux)
if [[ -r /exec-daemon/tmux.portal.conf ]]; then
  tmux_cmd+=(-f /exec-daemon/tmux.portal.conf)
fi

die() { printf '%s\n' "$*" >&2; exit 1; }
case "${1:-}" in
  start|stop|status|seed) ;;
  *) die "Usage: $0 {start|stop|status|seed}" ;;
esac
[[ $EUID != 0 && $admin != harbor_dev ]] || die "Run as a regular user other than harbor_dev."
[[ $(LC_ALL=C printf %s "$socket" | wc -c) -lt 108 ]] || die "Checkout path too long for Unix socket."
for tool in mariadb mariadb-install-db mariadbd tmux python3 flock; do
  command -v "$tool" >/dev/null || die "Missing $tool (see prerequisites in $0)."
done
for path in "$PWD/.test-data" "$dir" "$data" "$socket" "$pid" "$dir/config" "$dir/config/harbor"; do
  [[ ! -L $path ]] || die "Refusing symlink: $path"
done
mkdir -p "$dir"
[[ -O $dir ]] || die "Not the owner of $dir"
chmod 700 "$dir"
exec 9<"$dir"
flock -w 60 9 || die "Another dev-db command is busy."
unset MYSQL_PWD MYSQL_HOST MYSQL_UNIX_PORT MYSQLD_BOOTSTRAP

client() {
  local user=$1
  shift
  mariadb --no-defaults --protocol=socket --socket="$socket" --host=localhost \
    --user="$user" --connect-timeout=2 --skip-reconnect --batch --default-character-set=utf8mb4 "$@"
}

active() { "${tmux_cmd[@]}" has-session -t "=$session" 2>/dev/null; }

# Never signal a PID, follow a foreign socket, or fall back to the system server.
ready() {
  [[ -f $data/.harbor-dev && -S $socket && -O $socket && -f $pid ]] || return 1
  local pane server identity
  pane=$("${tmux_cmd[@]}" display-message -p -t "=$session:" '#{pane_pid}') || return 1
  server=$(<"$pid")
  [[ -n $pane && $server =~ ^[0-9]+$ && $(ps -p "$server" -o ppid=) -eq $pane ]] || return 1
  identity=$(client "$admin" -Nr -e 'SELECT @@datadir, @@socket, @@skip_networking') || return 1
  [[ $identity == "$data/"$'\t'"$socket"$'\t1' ]]
}

start() {
  if ready; then return; fi
  if active || [[ -e $socket || -e $pid ]]; then
    die "Unverified instance or stale socket/PID; inspect $dir before restarting."
  fi
  if [[ ! -e $data ]]; then
    mariadb-install-db --no-defaults --datadir="$data" --skip-test-db \
      --auth-root-authentication-method=socket --auth-root-socket-user="$admin" \
      >"$dir/install.log" 2>&1 || die "Initialization failed; see $dir/install.log"
    touch "$data/.harbor-dev"
  fi
  [[ -f $data/.harbor-dev ]] || die "Refusing to use an unrecognized datadir: $data"
  # mariadbd closes the terminal; keep a foreground shell attached for its lifetime.
  "${tmux_cmd[@]}" new-session -d -s "$session" -c "$dir" -- bash -c '"$@"; exit $?' dev-db \
    "$(command -v mariadbd)" --no-defaults --datadir="$data" --socket="$socket" \
    --pid-file="$pid" --log-error="$dir/server.log" --tmpdir="$dir" \
    --skip-networking --skip-name-resolve --local-infile=0 --secure-file-priv="$dir" 9<&-
  for ((i=0; i<300; i++)); do
    if ready 2>/dev/null; then chmod 600 "$socket"; return; fi
    active || break
    sleep 0.1
  done
  die "MariaDB did not become ready; see $dir/server.log"
}

seed() {
  ready || die "No verified dev database; run $0 start."
  client "$admin" <<'SQL'
CREATE DATABASE IF NOT EXISTS harbor_demo CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
CREATE USER IF NOT EXISTS 'harbor_dev'@'localhost' IDENTIFIED BY '';
GRANT ALL ON `harbor\_demo`.* TO 'harbor_dev'@'localhost';
GRANT SELECT (User, Host, plugin) ON mysql.user TO 'harbor_dev'@'localhost';
SQL
  client harbor_dev harbor_demo < scripts/dev-db.sql
  python3 - "$dir" <<'PY'
import json, pathlib, sys

root = pathlib.Path(sys.argv[1])
settings = root / "config/harbor/settings.json"
settings.parent.mkdir(parents=True, exist_ok=True)
if not settings.exists():
    profile = {"name": "Harbor Demo", "user": "harbor_dev", "tls": "VerifyIdentity",
               "transport": {"Unix": {"path": str(root / "mariadb.sock")}}}
    with settings.open("x") as out:
        json.dump({"profiles": [profile], "backup_dir": str(root / "backups")}, out, indent=2)
        out.write("\n")
PY
}

case "$1" in
  start) start; seed ;;
  seed) seed ;;
  stop)
    if ! active && [[ ! -e $socket && ! -e $pid ]]; then
      echo "Already stopped."; exit 0
    fi
    ready || die "Refusing to stop an unverified instance."
    client "$admin" -e SHUTDOWN
    for ((i=0; i<300; i++)); do
      if ! active && [[ ! -e $socket && ! -e $pid ]]; then
        echo "Stopped."; exit 0
      fi
      sleep 0.1
    done
    die "Shutdown timed out; see $dir/server.log" ;;
esac

ready || die "Stopped or unverified: $socket"
printf 'Running: %s (tmux: %s, TCP disabled)\n' "$socket" "$session"
printf 'Harbor Demo: harbor_dev@localhost, empty password; XDG_CONFIG_HOME=%q\n' "$dir/config"
client harbor_dev harbor_demo --table -e '
SELECT VERSION() AS version, (SELECT COUNT(*) FROM customers) AS customers,
  (SELECT COUNT(*) FROM products) AS products, (SELECT COUNT(*) FROM orders) AS orders,
  (SELECT COUNT(*) FROM order_items) AS order_items, (SELECT COUNT(*) FROM payments) AS payments'
