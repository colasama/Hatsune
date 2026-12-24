#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-0.1.0}"
ARCH="amd64"
PKG_DIR="out/deb/hatsune_${VERSION}_${ARCH}"

cargo build --release -p hatsune-app

rm -rf "$PKG_DIR"
mkdir -p "$PKG_DIR/DEBIAN" \
  "$PKG_DIR/usr/bin" \
  "$PKG_DIR/usr/share/applications"

cp target/release/hatsune "$PKG_DIR/usr/bin/hatsune"
chmod 755 "$PKG_DIR/usr/bin/hatsune"
cp packaging/linux/hatsune.desktop "$PKG_DIR/usr/share/applications/hatsune.desktop"

cat > "$PKG_DIR/DEBIAN/control" <<EOF
Package: hatsune
Version: ${VERSION}
Section: editors
Priority: optional
Architecture: ${ARCH}
Maintainer: Hatsune Contributors
Description: Local-first high-performance Markdown editor (GPUI)
EOF

dpkg-deb --build "$PKG_DIR"
echo "Built ${PKG_DIR}.deb"
