#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo build --offline --release -p resource-core
bundle=target/OjanMonitor.app
mkdir -p "$bundle/Contents/MacOS"
cp target/release/resource-core "$bundle/Contents/MacOS/"
swiftc -O resources-macos/Menu.swift -o "$bundle/Contents/MacOS/OjanMonitor"
cat > "$bundle/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.ojan.resources</string>
<key>CFBundleName</key><string>OjanMonitor</string>
<key>CFBundleExecutable</key><string>OjanMonitor</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>LSUIElement</key><true/>
</dict></plist>
PLIST
codesign --force --deep --sign - "$bundle"
codesign --verify --deep --strict "$bundle"
