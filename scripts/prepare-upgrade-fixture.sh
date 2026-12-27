#!/usr/bin/env bash
# Synthetic revision 0, never a released build. No DB, user settings or installs.
# The package manager must replace both marker executables and add GUI dependencies.
set -euo pipefail
source /etc/os-release
if [[ $(uname -m) != x86_64 ]] || ! { [[ "$ID" == ubuntu && "$VERSION_ID" == 24.04 ]] ||
                                       [[ "$ID" == almalinux && "$VERSION_ID" =~ ^9(\.[0-9]+)?$ ]]; }; then
  echo 'Run on x86_64 Ubuntu 24.04 or AlmaLinux 9.' >&2
  exit 1
fi
if [[ -z ${HARBOR_VERSION:-} ]]; then
  release=$(python3 "$(dirname "$0")/build-info.py" --release)
  HARBOR_VERSION=${release%-*}
fi
[[ "$HARBOR_VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
work=$(mktemp -d)
for package in harbor harbor-tui; do
  marker="$work/$package"
  printf '#!/bin/sh\necho "%s fixture"\n' "$package" > "$marker"
  if [[ "$ID" == ubuntu ]]; then
    stage="$work/$package-stage"
    mkdir -p "$stage/DEBIAN" "$stage/usr/bin"
    install -m 755 "$marker" "$stage/usr/bin/$package"
    cat > "$stage/DEBIAN/control" <<EOF
Package: $package
Version: $HARBOR_VERSION-0
Architecture: amd64
Maintainer: Harbor contributors <harbor@example.invalid>
Description: Synthetic Harbor package upgrade fixture, not for distribution
EOF
    dpkg-deb --root-owner-group --build "$stage" "$work/$package.deb" >&2
  else
    cat > "$work/$package.spec" <<EOF
Name: $package
Version: $HARBOR_VERSION
Release: 0.el9
Summary: Synthetic Harbor upgrade fixture
License: MIT
BuildArch: x86_64
%description
Package upgrade test marker, not for distribution.
%install
install -Dm755 "$marker" "%{buildroot}/usr/bin/$package"
%files
/usr/bin/$package
EOF
    rpmbuild -bb "$work/$package.spec" --define "_topdir $work" >&2
    mv "$work/RPMS/x86_64/$package-$HARBOR_VERSION-0.el9.x86_64.rpm" "$work/$package.rpm"
  fi
done
cat > "$work/settings.json" <<'JSON'
{
  "profiles": [{
    "id": "upgrade-1", "name": "UpgradeDB", "user": "harbor",
    "transport": {"Unix": {"path": "/tmp/fixture-only.sock"}},
    "read_only": true, "remember_password": false,
    "tls": "VerifyIdentity", "ca": null,
    "host": {"access": {"Ssh": {"target": "dba@upgrade.invalid", "port": 2222}},
             "elevation": "None", "service": "mariadb", "config_dir": ""},
    "future_profile_key": "zachovat"
  }, {
    "name": "LegacyDB", "user": "tester",
    "transport": {"Tcp": {"host": "legacy.invalid", "port": 3306}},
    "tls": "VerifyIdentity", "ca": null
  }],
  "desktop_theme": "terra", "tui_theme": "nocturne", "refresh_seconds": 10,
  "terminal_colors": "16", "ascii": false, "backup_dir": "/tmp/zálohy",
  "pending_password_removals": ["old-id"], "future_setting": true
}
JSON
printf '%s\n' "$work"
