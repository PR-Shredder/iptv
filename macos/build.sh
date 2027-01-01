#!/usr/bin/env bash
# Bouwt target/PulseTv-macos.zip: één app voor Macs met een Apple-chip en met Intel.
# Met PULSETV_TEST=0.8.1.2 wordt het de testapp, target/t.PulseTv-macos.zip.
set -euo pipefail
cd "$(dirname "$0")/.."
VLC=3.0.24
name=PulseTv id=nl.mijniptv.app
[ -z "${PULSETV_TEST:-}" ] || name=t.PulseTv id=nl.mijniptv.test
mkdir -p target
MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --release --target aarch64-apple-darwin
MACOSX_DEPLOYMENT_TARGET=10.13 cargo build --release --target x86_64-apple-darwin
version=${PULSETV_TEST:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
app="target/$name.app"
rm -rf "$app" target/icon.iconset
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/libvlc" target/icon.iconset
lipo -create target/{aarch64,x86_64}-apple-darwin/release/mijn-iptv -output "$app/Contents/MacOS/mijn-iptv"

vlc() { # architecture, checksum
    local dmg=target/vlc-$VLC-$1.dmg mount
    [ -f "$dmg" ] || curl -fL --retry 3 -o "$dmg" "https://get.videolan.org/vlc/$VLC/macosx/vlc-$VLC-$1.dmg"
    echo "$2  $dmg" | shasum -a 256 -c -
    mount=$(mktemp -d)
    hdiutil attach "$dmg" -nobrowse -readonly -quiet -mountpoint "$mount"
    rm -rf "target/vlc-$1"
    mkdir "target/vlc-$1"
    cp -R "$mount/VLC.app/Contents/MacOS/lib" "$mount/VLC.app/Contents/MacOS/plugins" "target/vlc-$1/"
    hdiutil detach "$mount" -quiet
}
vlc arm64 64a89d93cdd30b0e97131743e246373db82d6826ea882d265d46d74b136da2b7
vlc intel64 1ef6c903e2dc026d4e58ddf7b2a9ed0eb6f8caf80a9a9f46f96490340b962707
libvlc="$app/Contents/Resources/libvlc"
# Plugins that exist for one kind only stay as they are; VLC skips them on the other.
cp -R target/vlc-intel64/. "$libvlc"
cp -R target/vlc-arm64/. "$libvlc"
(cd target/vlc-arm64 && find . -name '*.dylib' -type f) | while read -r file; do
    if [ -f "target/vlc-intel64/$file" ]; then
        lipo -create "target/vlc-arm64/$file" "target/vlc-intel64/$file" -output "$libvlc/$file"
    fi
done

for size in 16 32 128 256; do
    sips -z $size $size assets/icon.png --out "target/icon.iconset/icon_${size}x$size.png" > /dev/null
done
iconutil -c icns target/icon.iconset -o "$app/Contents/Resources/icon.icns"
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
    <key>CFBundleName</key><string>$name</string>
    <key>CFBundleIdentifier</key><string>$id</string>
    <key>CFBundleExecutable</key><string>mijn-iptv</string>
    <key>CFBundleIconFile</key><string>icon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>10.13</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.video</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSLocalNetworkUsageDescription</key><string>To play streams from a server in your own network.</string>
</dict></plist>
EOF
# Without an Apple developer account: a local signature, which Apple chips require to run anything.
find "$app/Contents/Resources/libvlc" -name '*.dylib' -exec codesign --force --sign - {} +
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
zip="target/$name-macos.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
echo "Klaar: $zip"
