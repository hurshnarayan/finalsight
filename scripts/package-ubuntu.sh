#!/bin/sh
set -eu
umask 022

case "$1" in
    aarch64-unknown-linux-gnu)
        architecture=arm64
        machine='ARM aarch64'
        ;;
    x86_64-unknown-linux-gnu)
        architecture=amd64
        machine='x86-64'
        ;;
    *)
        echo "Unsupported Ubuntu package target: $1" >&2
        exit 1
        ;;
esac

case "$(LC_ALL=C file -b "$2")" in
    "ELF 64-bit LSB "*"$machine"*) ;;
    *)
        echo "Expected a Linux $architecture executable: $2" >&2
        exit 1
        ;;
esac

version=$(sed -n 's/^version = "\([^"]*\)"$/\1/p' Cargo.toml)
case "$version" in
    *-dev|*-dev.[0-9]*) ;;
    *)
        echo "Ubuntu development packages require a -dev version" >&2
        exit 1
        ;;
esac

package=finalsight-dev
output="dist/${package}_${version}_${architecture}.deb"
mkdir -p dist
work=$(mktemp -d dist/.ubuntu-package.XXXXXX)
trap 'rm -rf -- "$work"' EXIT
root="$work/root"
mkdir -p "$root/DEBIAN" "$root/usr/bin" "$root/usr/share/applications"
install -m 755 "$2" "$root/usr/bin/$package"
install -m 644 scripts/finalsight-dev.desktop "$root/usr/share/applications/$package.desktop"
extension=finalsight-cursor@hurshnarayan.github.io
extension_source="integrations/gnome-shell/$extension"
extension_target="$root/usr/share/gnome-shell/extensions/$extension"
mkdir -p "$extension_target"
install -m 644 "$extension_source/extension.js" "$extension_source/metadata.json" "$extension_target/"

cat > "$root/DEBIAN/control" <<EOF
Package: $package
Version: $version
Section: utils
Priority: optional
Architecture: $architecture
Maintainer: Finalsight project
Depends: libc6 (>= 2.31), libglib2.0-0t64 | libglib2.0-0, libglib2.0-bin, ca-certificates, xwayland, xdg-desktop-portal-gnome, gstreamer1.0-tools, gstreamer1.0-pipewire, gstreamer1.0-plugins-base, gstreamer1.0-plugins-good
Homepage: https://github.com/hurshnarayan/finalsight
Description: Experimental Finalsight desktop overlay for Ubuntu GNOME
 Captures screenshots on request and displays streamed responses in a
 nonactivating overlay. Supports offline mock mode and configured inference.
EOF

if command -v dpkg-deb >/dev/null 2>&1; then
    dpkg-deb --root-owner-group --build "$root" "$work/$package.deb"
elif [ "$(uname -s)" = Darwin ]; then
    bsdtar --format ustar --no-mac-metadata --no-xattrs --uid 0 --gid 0 --uname root --gname root -czf "$work/control.tar.gz" -C "$root/DEBIAN" ./control
    bsdtar --format ustar --no-mac-metadata --no-xattrs --uid 0 --gid 0 --uname root --gname root -czf "$work/data.tar.gz" -C "$root" ./usr
    printf '2.0\n' > "$work/debian-binary"
    (cd "$work" && bsdtar --format ar --uid 0 --gid 0 -cf "$package.deb" debian-binary control.tar.gz data.tar.gz)
else
    echo "Install dpkg-deb to package Finalsight on Linux." >&2
    exit 1
fi

chmod 644 "$work/$package.deb"
mv "$work/$package.deb" "$output"
printf '%s\n' "$output"
