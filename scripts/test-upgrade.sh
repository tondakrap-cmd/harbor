#!/usr/bin/env bash
# Synthetic revision 0 -> current packages. This is not a historical app migration.
set -euo pipefail
source "$(dirname "$0")/package-test.sh"
run_package_test upgrade.log '
  if [[ "$ID" == ubuntu ]]; then
    apt-get update
    apt-get install -y --no-install-recommends python3
  else
    dnf install -y python3 rpm-build
  fi
  fixture=$(bash /tests/prepare-upgrade-fixture.sh)
  if [[ "$ID" == ubuntu ]]; then
    apt-get install -y --no-install-recommends "$fixture/harbor.deb" "$fixture/harbor-tui.deb"
  else
    dnf install -y "$fixture/harbor.rpm" "$fixture/harbor-tui.rpm"
  fi
  for package in harbor harbor-tui; do
    check_installed "$package" "$HARBOR_VERSION-0"
    test "$("$package" --version)" = "$package fixture"
  done
  settings="$XDG_CONFIG_HOME/harbor/settings.json"
  install -Dm600 "$fixture/settings.json" "$settings"
  before=$(sha256sum "$settings")
  if python3 -c "import ctypes; ctypes.CDLL(\"libxkbcommon-x11.so.0\")" 2>/dev/null; then
    echo "Unexpected XKB dependency in the baseline" >&2
    exit 1
  fi
  if [[ "$ID" == ubuntu ]]; then
    apt-get install -y --no-install-recommends "$TUI" "$GUI"
    dpkg-query -W libxkbcommon-x11-0
  else
    dnf upgrade -y "$TUI" "$GUI"
    rpm -q libxkbcommon-x11
  fi
  for package in harbor harbor-tui; do
    check_installed "$package" "$RELEASE"
    test "$("$package" --version)" = "$package $HARBOR_VERSION"
  done
  test "$before" = "$(sha256sum "$settings")"
  python3 -c "import ctypes; ctypes.CDLL(\"libxkbcommon-x11.so.0\"); print(\"PASS new X11 runtime dependency\")"
  python3 /tests/test-pty.py --upgrade-settings "$settings"
  if [[ "$ID" == ubuntu ]]; then apt-get remove -y harbor harbor-tui; else dnf remove -y harbor harbor-tui; fi
  test "$before" = "$(sha256sum "$settings")"
  test ! -e /usr/bin/harbor
  test ! -e /usr/bin/harbor-tui
  echo "PASS synthetic $HARBOR_VERSION-0 to $RELEASE package upgrade; settings preserved through removal"
' "$@"
