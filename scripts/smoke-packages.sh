#!/usr/bin/env bash
# Clean containers: install, exercise, reinstall the same version and remove.
set -euo pipefail
source "$(dirname "$0")/package-test.sh"
run_package_test smoke/test.log '
      mkdir -p "$XDG_CONFIG_HOME/harbor"
      echo "profile-preservation-sentinel" > "$XDG_CONFIG_HOME/harbor/keep.txt"
      if [[ "$ID" == ubuntu ]]; then
        apt-get update
        apt-get install -y --no-install-recommends python3 "$TUI"
        dpkg-query -W -f="\${Depends}\n" harbor-tui
      else
        dnf install -y python3 "$TUI"
        rpm -q --requires harbor-tui
      fi
      test ! -e /usr/bin/harbor
      check_installed harbor-tui "$RELEASE"
      test "$(env -u DISPLAY -u WAYLAND_DISPLAY harbor-tui --version)" = "harbor-tui $HARBOR_VERSION"
      python3 /tests/test-pty.py
      if [[ "$ID" == ubuntu ]]; then
        apt-get install -y --reinstall "$TUI"
        apt-get install -y "$GUI"
        apt-get install -y --no-install-recommends xvfb libgl1-mesa-dri
        apt-get install -y --reinstall "$GUI"
      else
        dnf reinstall -y "$TUI"
        dnf install -y "$GUI"
        dnf install -y xorg-x11-server-Xvfb mesa-dri-drivers
        dnf reinstall -y "$GUI"
      fi
      for package in harbor harbor-tui; do
        check_installed "$package" "$RELEASE"
        test "$("$package" --version)" = "$package $HARBOR_VERSION"
      done
      test -s /usr/share/applications/harbor.desktop
      test -s /usr/share/icons/hicolor/scalable/apps/harbor.svg
      python3 -c "import ctypes; libraries = [\"libX11.so.6\", \"libXcursor.so.1\", \"libXrandr.so.2\", \"libXi.so.6\", \"libxkbcommon.so.0\", \"libxkbcommon-x11.so.0\", \"libwayland-client.so.0\", \"libEGL.so.1\", \"libGL.so.1\"]; [ctypes.CDLL(library) for library in libraries]; print(\"PASS GUI runtime libraries\")"
      # Exercise the installed GUI with Mesa software rendering. This is an Xvfb check,
      # not a replacement for desktop/VM, Wayland or HiDPI validation.
      Xvfb :99 -screen 0 1440x960x24 -ac >/tmp/xvfb.log 2>&1 &
      display_pid=$!
      trap "kill $display_pid 2>/dev/null || true" EXIT
      sleep 1
      set +e
      DISPLAY=:99 LIBGL_ALWAYS_SOFTWARE=1 timeout 5 harbor --demo >/tmp/gui.log 2>&1
      gui_result=$?
      set -e
      cat /tmp/gui.log
      test "$gui_result" = 124
      if [[ "$ID" == ubuntu ]]; then
        apt-get remove -y harbor harbor-tui
      else
        dnf remove -y harbor harbor-tui
      fi
      test "$(cat "$XDG_CONFIG_HOME/harbor/keep.txt")" = profile-preservation-sentinel
      test ! -e /usr/bin/harbor
      test ! -e /usr/bin/harbor-tui
      echo "PASS clean install, PTY, GUI startup in Xvfb, same-version reinstall and remove; cross-version upgrade not tested"
' "$@"
