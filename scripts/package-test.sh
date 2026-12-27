#!/usr/bin/env bash
# Shared by the clean install, upgrade and SSH tests. Package-manager commands
# run only inside Podman; only copies of the selected build are mounted.
verify_artifacts() (
  cd "$1"
  python3 - "$2" <<'PY'
import json, sys
info = json.load(open("BUILD-INFO.json"))
if f"{info['version']}-{info['packaging_revision']}" != sys.argv[1] or info["architecture"] != "x86_64":
    sys.exit("BUILD-INFO.json does not match the requested x86_64 release.")
PY
  # Hash exactly these two files; neither trust nor follow paths in a manifest.
  sha256sum "$3" "$4" | sort | diff -u <(sort SHA256SUMS) -
)

check_installed() {
  local package=$1 expected=$2 actual
  if [[ "$ID" == ubuntu ]]; then
    actual=$(dpkg-query -W -f='${db:Status-Status} ${Version}' "$package")
    expected="installed $expected"
  else
    actual=$(rpm -q --qf '%{VERSION}-%{RELEASE}' "$package")
    expected="$expected.el9"
  fi
  if [[ "$actual" != "$expected" ]]; then
    echo "$package: expected $expected, got $actual" >&2
    return 1
  fi
}

run_package_test() (
  set -euo pipefail
  cd "$(dirname "${BASH_SOURCE[0]}")/.."
  local log=$1 body=$2
  shift 2
  if (($# == 0)); then set -- ubuntu almalinux; fi
  release=$(python3 scripts/build-info.py --release)
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  mkdir "$work/tests"
  cp scripts/{package-test.sh,test-pty.py,test-ssh-tmux.py,prepare-upgrade-fixture.sh} "$work/tests/"
  for target in "$@"; do
    if [[ "$target" == ubuntu ]]; then
      image=docker.io/library/ubuntu:24.04
      directory=dist/ubuntu-24.04
      gui="harbor_${release}_amd64.deb"
      tui="harbor-tui_${release}_amd64.deb"
    elif [[ "$target" =~ ^almalinux(-9(\.[0-9]+)?)?$ ]]; then
      image=docker.io/library/almalinux:9
      gui="harbor-$release.el9.x86_64.rpm"
      tui="harbor-tui-$release.el9.x86_64.rpm"
      matches=()
      for candidate in dist/almalinux-9*; do
        [[ "$candidate" =~ ^dist/almalinux-9(\.[0-9]+)?$ ]] || continue
        [[ "$target" == almalinux || "$candidate" == "dist/$target" ]] || continue
        [[ -f "$candidate/$tui" && -f "$candidate/$gui" ]] || continue
        matches+=("$candidate")
      done
      if ((${#matches[@]} != 1)); then
        echo "Expected one AlmaLinux 9 build of $release, found ${#matches[@]}. Specify almalinux-9.N if ambiguous." >&2
        exit 1
      fi
      directory=${matches[0]}
    else
      echo 'Use ubuntu, almalinux or almalinux-9.N.' >&2
      exit 1
    fi
    stage=$(mktemp -d "$work/target.XXXXXXXX")
    cp "$directory/$gui" "$directory/$tui" "$directory"/{SHA256SUMS,BUILD-INFO.json} "$stage/"
    verify_artifacts "$stage" "$release" "$gui" "$tui"
    mkdir -p "$(dirname "$directory/$log")"
    podman run --rm \
      -e http_proxy -e https_proxy -e no_proxy -e HTTP_PROXY -e HTTPS_PROXY -e NO_PROXY \
      -e RELEASE="$release" -e HARBOR_VERSION="${release%-*}" -e GUI="/packages/$gui" -e TUI="/packages/$tui" \
      -v "$work/tests:/tests:ro,Z" -v "$stage:/packages:ro,Z" \
      "$image" bash -euo pipefail -c '
        source /etc/os-release
        source /tests/package-test.sh
        export DEBIAN_FRONTEND=noninteractive HARBOR_TUI_BINARY=/usr/bin/harbor-tui
        export XDG_CONFIG_HOME=/tmp/harbor-test-config
        echo "Testing Harbor $RELEASE on $ID $VERSION_ID"
      '"$body" 2>&1 | tee "$directory/$log"
  done
)
