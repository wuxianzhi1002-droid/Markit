#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-0.9.1}"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT_DIR/target}"
WORK_DIR="$TARGET_DIR/macos-bundle"
APP_BUNDLE="$WORK_DIR/Markit.app"
DMG_STAGE="$WORK_DIR/dmg-stage"
ICONSET_DIR="$WORK_DIR/Markit.iconset"
OUT_DMG="$TARGET_DIR/Markit-${VERSION}-macos-universal.dmg"

rm -rf "$WORK_DIR" "$OUT_DMG"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources" "$DMG_STAGE" "$ICONSET_DIR"

echo "==> Building Markit for aarch64-apple-darwin"
cargo build --release --locked --manifest-path "$ROOT_DIR/Cargo.toml" --target aarch64-apple-darwin

echo "==> Building Markit for x86_64-apple-darwin"
cargo build --release --locked --manifest-path "$ROOT_DIR/Cargo.toml" --target x86_64-apple-darwin

echo "==> Creating universal binary"
lipo -create \
  "$TARGET_DIR/aarch64-apple-darwin/release/Markit" \
  "$TARGET_DIR/x86_64-apple-darwin/release/Markit" \
  -output "$APP_BUNDLE/Contents/MacOS/Markit"
chmod +x "$APP_BUNDLE/Contents/MacOS/Markit"
lipo -info "$APP_BUNDLE/Contents/MacOS/Markit"

echo "==> Generating Markit.icns"
SRC_PNG="$ROOT_DIR/assets/markit-1024.png"
for sz in 16 32 128 256 512; do
  sips -z "$sz" "$sz" "$SRC_PNG" --out "$ICONSET_DIR/icon_${sz}x${sz}.png" >/dev/null
  sz2=$((sz * 2))
  sips -z "$sz2" "$sz2" "$SRC_PNG" --out "$ICONSET_DIR/icon_${sz}x${sz}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET_DIR" -o "$APP_BUNDLE/Contents/Resources/Markit.icns"

echo "==> Writing Info.plist"
cat > "$APP_BUNDLE/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>Markit</string>
  <key>CFBundleDisplayName</key>
  <string>Markit</string>
  <key>CFBundleIdentifier</key>
  <string>io.github.wuxianzhi1002.markit</string>
  <key>CFBundleExecutable</key>
  <string>Markit</string>
  <key>CFBundleIconFile</key>
  <string>Markit</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key>
      <string>Markdown Document</string>
      <key>CFBundleTypeRole</key>
      <string>Editor</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>net.daringfireball.markdown</string>
        <string>public.markdown</string>
      </array>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>md</string>
        <string>markdown</string>
        <string>mdown</string>
        <string>mkd</string>
        <string>mmd</string>
      </array>
    </dict>
  </array>
  <key>UTImportedTypeDeclarations</key>
  <array>
    <dict>
      <key>UTTypeIdentifier</key>
      <string>net.daringfireball.markdown</string>
      <key>UTTypeDescription</key>
      <string>Markdown Document</string>
      <key>UTTypeConformsTo</key>
      <array>
        <string>public.plain-text</string>
      </array>
      <key>UTTypeTagSpecification</key>
      <dict>
        <key>public.filename-extension</key>
        <array>
          <string>md</string>
          <string>markdown</string>
          <string>mdown</string>
          <string>mkd</string>
          <string>mmd</string>
        </array>
        <key>public.mime-type</key>
        <array>
          <string>text/markdown</string>
          <string>text/x-markdown</string>
        </array>
      </dict>
    </dict>
  </array>
</dict>
</plist>
EOF

echo "==> Ad-hoc signing Markit.app"
codesign --force --deep --sign - "$APP_BUNDLE"

echo "==> Building DMG"
cp -R "$APP_BUNDLE" "$DMG_STAGE/Markit.app"
ln -s /Applications "$DMG_STAGE/Applications"
if [ -f "$ROOT_DIR/LICENSE" ]; then
  cp "$ROOT_DIR/LICENSE" "$DMG_STAGE/LICENSE.txt"
fi
cp "$ROOT_DIR/README.md" "$DMG_STAGE/README.md"

hdiutil create \
  -volname "Markit" \
  -srcfolder "$DMG_STAGE" \
  -ov \
  -format UDZO \
  "$OUT_DMG"

echo "==> Built $OUT_DMG"
ls -lh "$OUT_DMG"
