#!/usr/bin/env bash
# Rebuild DEB metadata on Ubuntu using binaries already built on Ubuntu.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_HOME="${CARGO_HOME:-$PWD/.build-tools/cargo}"
output="$PWD/dist/ubuntu-24.04"
release=$(python3 scripts/build-info.py --release)
work=$(mktemp -d "$output/repackage.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir "$work/input" "$work/result"
cp -r packaging/deb "$work/"
python3 scripts/build-info.py "$work/current.json"
# Use the exact versioned pair recorded by the last native build, never a glob.
previous=$(python3 - "$output/BUILD-INFO.json" "$work/current.json" <<'PY'
import json, sys
previous = json.load(open(sys.argv[1]))
current = json.load(open(sys.argv[2]))
if any(previous[key] != current[key] for key in ("source_sha256", "version")):
    sys.exit("Application sources or version changed; perform a full Ubuntu build.")
if 'VERSION_ID="24.04"' not in previous['os_release'] or previous['architecture'] != 'x86_64':
    sys.exit("Expected an Ubuntu 24.04 x86_64 build.")
revision = previous["packaging_revision"]
if type(revision) is not int or not 1 <= revision <= current["packaging_revision"]:
    sys.exit("Invalid package revision or attempted downgrade.")
print(f"{previous['version']}-{revision}")
PY
)
for package in harbor harbor-tui; do
  cp "$output/${package}_${previous}_amd64.deb" "$work/input/"
done
(cd "$work/input" && sha256sum *.deb | sort | diff -u <(sort "$output/SHA256SUMS") -)
podman run --rm --network=none \
  -e HARBOR_VERSION="${release%-*}" -e HARBOR_REVISION="${release##*-}" -e PREVIOUS="$previous" \
  -v "$work:/work:Z" \
  docker.io/library/ubuntu:24.04 bash -euc '
    for package in harbor harbor-tui; do
      original="/work/input/${package}_${PREVIOUS}_amd64.deb"
      test "$(dpkg-deb --field "$original" Version)" = "$PREVIOUS"
      test "$(dpkg-deb --field "$original" Package)" = "$package"
      stage=$(mktemp -d)
      dpkg-deb --raw-extract "$original" "$stage"
      original_hash=$(sha256sum "$stage/usr/bin/$package")
      sed -e "s/@VERSION@/$HARBOR_VERSION/g" -e "s/@REVISION@/$HARBOR_REVISION/g" "/work/deb/$package.control" > "$stage/DEBIAN/control"
      result="/work/result/${package}_${HARBOR_VERSION}-${HARBOR_REVISION}_amd64.deb"
      dpkg-deb --root-owner-group --build "$stage" "$result"
      verify=$(mktemp -d)
      dpkg-deb --extract "$result" "$verify"
      test "${original_hash%% *}" = "$(sha256sum "$verify/usr/bin/$package" | cut -d" " -f1)"
      dpkg-deb --field "$result" Package Version Depends
      rm -rf "$stage" "$verify"
    done
    cd /work/result
    sha256sum *.deb > SHA256SUMS
  ' 2>&1 | tee "$output/repackage.log"
python3 - "$output/BUILD-INFO.json" "$work/current.json" "$work/result/BUILD-INFO.json" <<'PY'
import datetime, json, pathlib, sys
info = json.load(open(sys.argv[1]))
current = json.load(open(sys.argv[2]))
info.update({key: current[key] for key in ['packaging_revision', 'packaging_sha256']})
info['repackaged_at_utc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
info['repackage_note'] = 'DEB metadata rebuilt on Ubuntu 24.04; original Ubuntu binaries preserved byte for byte.'
pathlib.Path(sys.argv[3]).write_text(json.dumps(info, indent=2)+'\n')
PY
mv "$work/result/"* "$output/"
