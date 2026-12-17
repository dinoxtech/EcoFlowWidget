#!/bin/bash
# Builds "EcoFlow Widget.app" (Apple Silicon + Intel) and a zip for friends.
# Run on a Mac from this folder:  bash build-mac.sh
set -e
cd "$(dirname "$0")"

if ! command -v cargo >/dev/null; then
  echo "Встановлюю Rust (одноразово)…"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
  source "$HOME/.cargo/env"
fi
xcode-select -p >/dev/null 2>&1 || { echo "Потрібні Command Line Tools: запусти 'xcode-select --install' і повтори."; exit 1; }

rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin

VER=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
APP="dist/EcoFlow Widget.app"
rm -rf "$APP"; mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create -output "$APP/Contents/MacOS/EcoFlow Widget" \
  target/aarch64-apple-darwin/release/ecoflow_widget target/x86_64-apple-darwin/release/ecoflow_widget

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>EcoFlow Widget</string>
  <key>CFBundleDisplayName</key><string>EcoFlow Widget</string>
  <key>CFBundleIdentifier</key><string>com.dinoxtech.ecoflowwidget</string>
  <key>CFBundleExecutable</key><string>EcoFlow Widget</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VER</string>
  <key>CFBundleVersion</key><string>$VER</string>
  <key>NSHumanReadableCopyright</key><string>DinoxTech · https://dinoxtech.com/</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
EOF

codesign --force --deep --sign - "$APP"     # ad-hoc signature (no Apple developer account needed)
cd dist && rm -f "EcoFlowWidget-$VER-macOS.zip"
ditto -c -k --keepParent "EcoFlow Widget.app" "EcoFlowWidget-$VER-macOS.zip"
echo
echo "Готово: dist/EcoFlow Widget.app і dist/EcoFlowWidget-$VER-macOS.zip"
echo "Запуск: open \"dist/EcoFlow Widget.app\""
