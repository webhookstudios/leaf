#!/bin/sh
# Builds dist/leaf_<version>_<arch>.deb from a release build. Needs cargo and dpkg-deb.
#
# Same package name, command, menu entry and icon name as Leaf 1.x, which this replaces
# (notes, theme and start-at-login all carry over).
#
#   /usr/bin/leaf                  the program (one file; fonts and icons are built in)
#   /usr/share/applications/       the menu entry
#   /usr/share/icons/hicolor/      the app icon
set -e

ROOT="$(cd "$(dirname "$0")" && pwd)"
PKG=leaf
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1 | sed 's/-/~/')"
ARCH="$(dpkg --print-architecture)"

cargo build --release -p leaf --manifest-path "$ROOT/Cargo.toml"

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
install -d "$STAGE/DEBIAN" "$STAGE/usr/bin" "$STAGE/usr/share/applications" \
    "$STAGE/usr/share/icons/hicolor/scalable/apps" "$STAGE/usr/share/icons/hicolor/256x256/apps" \
    "$STAGE/usr/share/doc/$PKG"
install -m 755 "$ROOT/target/release/leaf" "$STAGE/usr/bin/leaf"
install -m 644 "$ROOT/packaging/linux/leaf.desktop" "$STAGE/usr/share/applications/"
install -m 644 "$ROOT/packaging/linux/leaf.svg" "$STAGE/usr/share/icons/hicolor/scalable/apps/"
install -m 644 "$ROOT/packaging/icons/256x256.png" "$STAGE/usr/share/icons/hicolor/256x256/apps/leaf.png"

cat > "$STAGE/usr/share/doc/$PKG/copyright" <<EOT
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: Leaf
Source: https://github.com/webhookstudios/leaf

Files: *
Copyright: 2026 Kaleb Schuster
License: Expat
$(sed 's/^$/./; s/^/ /' "$ROOT/LICENSE" | tail -n +4)

Files: fonts (built into the program)
Copyright: 2023 The Young Serif Project Authors; 2015 The Public Sans Project Authors
License: OFL-1.1

Files: libraries (built into the program)
Copyright: their authors
License: MIT, Apache-2.0, Zlib, BSD-3-Clause, ISC, OFL-1.1
EOT
chmod 644 "$STAGE/usr/share/doc/$PKG/copyright"

# The window needs EGL and xkbcommon, loaded when Leaf starts. The glibc floor is whatever
# this build machine linked against, so official builds are made on an older system (see
# .github/workflows/release.yml).
GLIBC="$(objdump -T "$STAGE/usr/bin/leaf" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -Vu | tail -1)"
cat > "$STAGE/DEBIAN/control" <<EOT
Package: $PKG
Version: $VERSION
Architecture: $ARCH
Maintainer: webhookstudios <354619278+webhookstudios@users.noreply.github.com>
Installed-Size: $(du -sk "$STAGE/usr" | cut -f1)
Depends: libc6 (>= $GLIBC), libgcc-s1, libegl1, libxkbcommon0, libx11-6, libxcursor1, libxrandr2, libxi6, libxkbcommon-x11-0
Recommends: fontconfig
Section: utils
Priority: optional
Homepage: https://webhookstudioapps.netlify.app
Description: Sticky notes for your desktop
 Leaf puts simple sticky notes on your desktop. Each note is its own window you
 can drag, resize, recolor and keep on top. Give a note a title, roll it up to
 just its title bar, and make words bold, underlined, bigger or smaller.
 Everything saves as you type.
 .
 Part of the Sedge family of webhookstudios apps.
EOT

mkdir -p "$ROOT/dist"
OUT="$ROOT/dist/${PKG}_${VERSION}_${ARCH}.deb"
dpkg-deb --root-owner-group --build "$STAGE" "$OUT" >/dev/null
echo "Built $OUT"
