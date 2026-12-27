#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
source /etc/os-release
if [[ $(uname -m) != x86_64 ]]; then echo 'Only the x86_64 matrix is configured.' >&2; exit 1; fi
if [[ "$ID" == ubuntu && "$VERSION_ID" == 24.04 ]]; then format=deb
elif [[ "$ID" == almalinux && "$VERSION_ID" =~ ^9(\.[0-9]+)?$ ]]; then format=rpm
else echo 'Build packages on Ubuntu 24.04 or AlmaLinux 9, respectively.' >&2; exit 1; fi
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_HOME="${CARGO_HOME:-$PWD/.build-tools/cargo}"
export CARGO_TARGET_DIR="$PWD/target"
test -f Cargo.lock
command -v grep >/dev/null
release=$(python3 scripts/build-info.py --release)
version=${release%-*}
revision=${release##*-}
cargo build --locked --offline --release -p harbor-tui -p harbor-desktop
for package in harbor harbor-tui; do
  [[ $("target/release/$package" --version) == "$package $version" ]]
done
tree=$(cargo tree --locked --offline -p harbor-tui --prefix none)
if grep -E '^(eframe|egui|winit|glutin|wayland-client|x11-dl) ' <<< "$tree"; then
  echo 'Unexpected desktop dependency in TUI' >&2; exit 1
fi
python3 scripts/licenses.py
directory="$PWD/dist/$ID-$VERSION_ID"
mkdir -p "$directory"
# Keep the last complete build intact if either package fails validation.
output=$(mktemp -d "$directory/build.XXXXXXXX")
trap 'rm -rf "$output"' EXIT
artifacts=()
if [[ "$format" == rpm ]]; then
  mkdir -p "$PWD/dist/rpmbuild"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}
  rpmbuild -bb packaging/rpm/harbor.spec --define "_topdir $PWD/dist/rpmbuild" --define '_tmppath /tmp' --define "harbor_repo $PWD" --define "harbor_version $version" --define "harbor_release $revision"
  for package in harbor harbor-tui; do
    artifact="$package-$release.el9.x86_64.rpm"
    cp "dist/rpmbuild/RPMS/x86_64/$artifact" "$output/"
    [[ $(rpm -qp --qf '%{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}' "$output/$artifact") == "${artifact%.rpm}" ]]
    artifacts+=("$artifact")
  done
else
  for package in harbor harbor-tui; do
    stage=$(mktemp -d "$output/deb-stage.XXXXXX")
    mkdir -p "$stage/DEBIAN" "$stage/usr/bin" "$stage/usr/share/doc/$package"
    sed -e "s/@VERSION@/$version/g" -e "s/@REVISION@/$revision/g" "packaging/deb/$package.control" > "$stage/DEBIAN/control"
    install -m 755 "target/release/$package" "$stage/usr/bin/$package"
    install -m 644 LICENSE "$stage/usr/share/doc/$package/copyright"
    install -m 644 README.md "$stage/usr/share/doc/$package/README.md"
    cp -r "target/licenses/$package" "$stage/usr/share/doc/$package/third-party"
    if [[ "$package" == harbor ]]; then
      mkdir -p "$stage/usr/share/applications" "$stage/usr/share/icons/hicolor/scalable/apps"
      install -m 644 packaging/harbor.desktop "$stage/usr/share/applications/harbor.desktop"
      install -m 644 packaging/harbor.svg "$stage/usr/share/icons/hicolor/scalable/apps/harbor.svg"
      cat crates/harbor-desktop/assets/FONT-LICENSE.txt >> "$stage/usr/share/doc/$package/copyright"
    fi
    artifact="${package}_${release}_amd64.deb"
    dpkg-deb --root-owner-group --build "$stage" "$output/$artifact"
    [[ $(dpkg-deb --field "$output/$artifact" Version) == "$release" ]]
    [[ $(dpkg-deb --field "$output/$artifact" Package) == "$package" ]]
    artifacts+=("$artifact")
  done
fi
(cd "$output" && sha256sum "${artifacts[@]}" > SHA256SUMS)
python3 scripts/build-info.py "$output/BUILD-INFO.json"
for file in "${artifacts[@]}" BUILD-INFO.json SHA256SUMS; do
  mv "$output/$file" "$directory/"
done
printf 'Packages created in %s. Installation and runtime validation are separate checks.\n' "$directory"
