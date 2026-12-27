#!/usr/bin/env bash
# Offline Ubuntu check for CI: extract into private directories, never install.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/package-test.sh
release=$(python3 scripts/build-info.py --release)
version=${release%-*}
directory=dist/ubuntu-24.04
verify_artifacts "$directory" "$release" "harbor_${release}_amd64.deb" "harbor-tui_${release}_amd64.deb"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fixture=$(TMPDIR="$work" HARBOR_VERSION="$version" bash scripts/prepare-upgrade-fixture.sh)
export HOME="$work/home" XDG_CONFIG_HOME="$work/config"
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
for package in harbor-tui harbor; do
  deb="$directory/${package}_${release}_amd64.deb"
  baseline="$fixture/$package.deb"
  [[ $(dpkg-deb -f "$baseline" Package) == "$package" ]]
  [[ $(dpkg-deb -f "$baseline" Version) == "$version-0" ]]
  dpkg --compare-versions "$version-0" lt "$release"
  [[ $(dpkg-deb -f "$deb" Version) == "$release" ]]
  [[ $(dpkg-deb -f "$deb" Package) == "$package" ]]
  [[ $(dpkg-deb -f "$deb" Architecture) == amd64 ]]
  dpkg-deb --extract "$deb" "$work/$package"
  binary="$work/$package/usr/bin/$package"
  [[ $("$binary" --version) == "$package $version" ]]
  test -s "$work/$package/usr/share/doc/$package/third-party/index.json"
done
test ! -e "$work/harbor-tui/usr/bin/harbor"
test -s "$work/harbor/usr/share/applications/harbor.desktop"
test -s "$work/harbor/usr/share/icons/hicolor/scalable/apps/harbor.svg"
HARBOR_TUI_BINARY="$work/harbor-tui/usr/bin/harbor-tui" \
  python3 scripts/test-pty.py --upgrade-settings "$fixture/settings.json"
echo "PASS DEB $release metadata, payloads and upgrade fixture (no package installation)"
