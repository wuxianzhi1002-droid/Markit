#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-0.9.0}"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT_DIR/target}"
BIN_PATH="$TARGET_DIR/release/Markit"
WORK_DIR="$TARGET_DIR/linux-package"
ICON_DIR="$WORK_DIR/icons"
DEB_ROOT="$WORK_DIR/deb-root"
TAR_STAGE="$WORK_DIR/tar-stage"
PKG_NAME="Markit-${VERSION}-linux-x86_64"
OUT_DEB="$TARGET_DIR/${PKG_NAME}.deb"
OUT_TAR="$TARGET_DIR/${PKG_NAME}.tar.gz"

if [[ ! -x "$BIN_PATH" ]]; then
  echo "==> Building Markit release binary"
  cargo build --release --locked --manifest-path "$ROOT_DIR/Cargo.toml"
fi

rm -rf "$WORK_DIR" "$OUT_DEB" "$OUT_TAR"
mkdir -p "$ICON_DIR" "$DEB_ROOT/DEBIAN" \
  "$DEB_ROOT/usr/bin" \
  "$DEB_ROOT/usr/share/applications" \
  "$DEB_ROOT/usr/share/mime/packages" \
  "$DEB_ROOT/usr/share/icons/hicolor/128x128/apps" \
  "$DEB_ROOT/usr/share/icons/hicolor/256x256/apps" \
  "$DEB_ROOT/usr/share/icons/hicolor/512x512/apps" \
  "$DEB_ROOT/usr/share/doc/markit" \
  "$TAR_STAGE/$PKG_NAME"

echo "==> Preparing icons"
cp "$ROOT_DIR/assets/markit-icon.png" "$ICON_DIR/markit-128.png"
if python3 -c "import PIL.Image" >/dev/null 2>&1; then
  python3 - "$ROOT_DIR/assets/markit-1024.png" "$ICON_DIR" <<'PY'
import sys
from pathlib import Path
from PIL import Image

src = Path(sys.argv[1])
out = Path(sys.argv[2])
resample = getattr(Image, "Resampling", Image).LANCZOS
with Image.open(src) as img:
    for sz in (256, 512):
        resized = img.resize((sz, sz), resample)
        resized.save(out / f"markit-{sz}.png")
PY
elif command -v convert >/dev/null 2>&1; then
  convert "$ROOT_DIR/assets/markit-1024.png" -resize 256x256 "$ICON_DIR/markit-256.png"
  convert "$ROOT_DIR/assets/markit-1024.png" -resize 512x512 "$ICON_DIR/markit-512.png"
else
  echo "Neither python3-pil nor ImageMagick convert is available to resize PNG icons." >&2
  exit 1
fi

echo "==> Staging Debian package root"
install -m 0755 "$BIN_PATH" "$DEB_ROOT/usr/bin/Markit"
ln -sf Markit "$DEB_ROOT/usr/bin/markit"
install -m 0644 "$ICON_DIR/markit-128.png" "$DEB_ROOT/usr/share/icons/hicolor/128x128/apps/markit.png"
install -m 0644 "$ICON_DIR/markit-256.png" "$DEB_ROOT/usr/share/icons/hicolor/256x256/apps/markit.png"
install -m 0644 "$ICON_DIR/markit-512.png" "$DEB_ROOT/usr/share/icons/hicolor/512x512/apps/markit.png"
install -m 0644 "$ROOT_DIR/README.md" "$DEB_ROOT/usr/share/doc/markit/README.md"
if [[ -f "$ROOT_DIR/LICENSE" ]]; then
  install -m 0644 "$ROOT_DIR/LICENSE" "$DEB_ROOT/usr/share/doc/markit/LICENSE"
fi

cat > "$DEB_ROOT/usr/share/applications/markit.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Markit
GenericName=Markdown Reader & Editor
Comment=Fast pure-Rust GPUI Markdown reader and editor
Exec=/usr/bin/Markit %U
Icon=markit
Terminal=false
Categories=Office;Utility;TextEditor;
MimeType=text/markdown;text/x-markdown;
StartupNotify=true
StartupWMClass=markit
EOF

cat > "$DEB_ROOT/usr/share/mime/packages/markit.xml" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="text/markdown">
    <comment>Markdown Document</comment>
    <glob pattern="*.md"/>
    <glob pattern="*.markdown"/>
    <glob pattern="*.mdown"/>
    <glob pattern="*.mkd"/>
    <glob pattern="*.mmd"/>
  </mime-type>
</mime-info>
EOF

echo "==> Computing shared library dependencies via dpkg-shlibdeps"
SHLIB_DIR="$WORK_DIR/shlib"
mkdir -p "$SHLIB_DIR/debian"
cat > "$SHLIB_DIR/debian/control" <<'EOF'
Source: markit

Package: markit
Architecture: amd64
EOF

SHLIBS=""
if command -v dpkg-shlibdeps >/dev/null 2>&1; then
  SHLIBS="$(cd "$SHLIB_DIR" && dpkg-shlibdeps -O "$DEB_ROOT/usr/bin/Markit" 2>/dev/null | sed -n 's/^shlibs:Depends=//p' | head -n 1 || true)"
fi
if [[ -n "$SHLIBS" ]]; then
  DEPENDS="${SHLIBS}, libvulkan1 | libegl1"
else
  DEPENDS="libc6 (>= 2.35), libgcc-s1, libfontconfig1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libxcb1, libvulkan1 | libegl1"
fi
echo "Resolved Depends: $DEPENDS"

INSTALLED_KB="$(du -sk "$DEB_ROOT/usr" | awk '{print $1}')"
cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: markit
Version: ${VERSION}
Section: editors
Priority: optional
Architecture: amd64
Installed-Size: ${INSTALLED_KB}
Depends: ${DEPENDS}
Recommends: xdg-desktop-portal
Maintainer: Markit <https://github.com/wuxianzhi1002-droid/Markit>
Homepage: https://github.com/wuxianzhi1002-droid/Markit
Description: Fast pure-Rust GPUI Markdown reader and editor
 Markit is a lightweight native Markdown desktop reader and editor built with
 Rust and GPUI 0.3.0, supporting Wayland and X11 with inline LaTeX math,
 adaptive wireframe tables, split preview, and PDF export.
EOF

cat > "$DEB_ROOT/DEBIAN/postinst" <<'EOF'
#!/usr/bin/env sh
set -e
if command -v update-mime-database >/dev/null 2>&1; then
  update-mime-database /usr/share/mime || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
exit 0
EOF
chmod 0755 "$DEB_ROOT/DEBIAN/postinst"

cat > "$DEB_ROOT/DEBIAN/postrm" <<'EOF'
#!/usr/bin/env sh
set -e
if command -v update-mime-database >/dev/null 2>&1; then
  update-mime-database /usr/share/mime || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
exit 0
EOF
chmod 0755 "$DEB_ROOT/DEBIAN/postrm"

echo "==> Building Debian package: $OUT_DEB"
dpkg-deb --build --root-owner-group "$DEB_ROOT" "$OUT_DEB"
dpkg-deb --info "$OUT_DEB"
dpkg-deb --contents "$OUT_DEB"

echo "==> Building portable tarball: $OUT_TAR"
install -m 0755 "$BIN_PATH" "$TAR_STAGE/$PKG_NAME/Markit"
install -m 0644 "$ICON_DIR/markit-256.png" "$TAR_STAGE/$PKG_NAME/markit.png"
install -m 0644 "$ROOT_DIR/README.md" "$TAR_STAGE/$PKG_NAME/README.md"
if [[ -f "$ROOT_DIR/LICENSE" ]]; then
  install -m 0644 "$ROOT_DIR/LICENSE" "$TAR_STAGE/$PKG_NAME/LICENSE"
fi

cat > "$TAR_STAGE/$PKG_NAME/markit.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Markit
GenericName=Markdown Reader & Editor
Comment=Fast pure-Rust GPUI Markdown reader and editor
Exec=Markit %U
Icon=markit
Terminal=false
Categories=Office;Utility;TextEditor;
MimeType=text/markdown;text/x-markdown;
StartupNotify=true
StartupWMClass=markit
EOF

cat > "$DEB_ROOT/usr/share/mime/packages/markit.xml" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="text/markdown">
    <comment>Markdown Document</comment>
    <glob pattern="*.md"/>
    <glob pattern="*.markdown"/>
    <glob pattern="*.mdown"/>
    <glob pattern="*.mkd"/>
    <glob pattern="*.mmd"/>
  </mime-type>
</mime-info>
EOF

cp "$DEB_ROOT/usr/share/mime/packages/markit.xml" "$TAR_STAGE/$PKG_NAME/markit.xml"

cat > "$TAR_STAGE/$PKG_NAME/install.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
SRC_DIR="$(cd "$(dirname "$0")" && pwd)"
BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
ICON_DIR="$DATA_DIR/icons/hicolor/256x256/apps"
APP_DIR="$DATA_DIR/applications"
MIME_DIR="$DATA_DIR/mime"

mkdir -p "$BIN_DIR" "$ICON_DIR" "$APP_DIR" "$MIME_DIR/packages"
install -m 0755 "$SRC_DIR/Markit" "$BIN_DIR/Markit"
ln -sf Markit "$BIN_DIR/markit"
install -m 0644 "$SRC_DIR/markit.png" "$ICON_DIR/markit.png"
install -m 0644 "$SRC_DIR/markit.xml" "$MIME_DIR/packages/markit.xml"
sed "s|^Exec=.*|Exec=\"$BIN_DIR/Markit\" %U|" "$SRC_DIR/markit.desktop" > "$APP_DIR/markit.desktop"
chmod 0644 "$APP_DIR/markit.desktop"

if command -v update-mime-database >/dev/null 2>&1; then
  update-mime-database "$MIME_DIR" || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q "$APP_DIR" || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f "$DATA_DIR/icons/hicolor" || true
fi
echo "Installed Markit to $BIN_DIR/Markit"
EOF
chmod 0755 "$TAR_STAGE/$PKG_NAME/install.sh"

tar -czf "$OUT_TAR" -C "$TAR_STAGE" "$PKG_NAME"
echo "==> Tarball contents:"
tar -tzf "$OUT_TAR"
ls -lh "$OUT_DEB" "$OUT_TAR"
