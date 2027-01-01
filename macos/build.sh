#!/usr/bin/env bash
# Bouwt target/MijnIPTV-macos-<soort>.zip voor de Mac waarop je dit uitvoert (Apple-chip of Intel).
set -euo pipefail
cd "$(dirname "$0")/.."
VLC=3.0.24
case $(uname -m) in
    arm64) kind=apple arch=arm64 sum=64a89d93cdd30b0e97131743e246373db82d6826ea882d265d46d74b136da2b7
        export MACOSX_DEPLOYMENT_TARGET=11.0 ;;
    x86_64) kind=intel arch=intel64 sum=1ef6c903e2dc026d4e58ddf7b2a9ed0eb6f8caf80a9a9f46f96490340b962707
        export MACOSX_DEPLOYMENT_TARGET=10.13 ;;
esac
mkdir -p target
dmg=target/vlc-$VLC-$arch.dmg
[ -f "$dmg" ] || curl -fL --retry 3 -o "$dmg" "https://get.videolan.org/vlc/$VLC/macosx/vlc-$VLC-$arch.dmg"
echo "$sum  $dmg" | shasum -a 256 -c -

cargo build --release
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app="target/Mijn IPTV.app"
rm -rf "$app" target/icon.iconset
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/libvlc" target/icon.iconset
cp target/release/mijn-iptv "$app/Contents/MacOS/"

mount=$(mktemp -d)
hdiutil attach "$dmg" -nobrowse -readonly -quiet -mountpoint "$mount"
cp -R "$mount/VLC.app/Contents/MacOS/lib" "$mount/VLC.app/Contents/MacOS/plugins" "$app/Contents/Resources/libvlc/"
hdiutil detach "$mount" -quiet

for size in 16 32 128 256; do
    sips -z $size $size assets/icon.png --out "target/icon.iconset/icon_${size}x$size.png" > /dev/null
done
iconutil -c icns target/icon.iconset -o "$app/Contents/Resources/icon.icns"
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
    <key>CFBundleName</key><string>Mijn IPTV</string>
    <key>CFBundleIdentifier</key><string>nl.mijniptv.app</string>
    <key>CFBundleExecutable</key><string>mijn-iptv</string>
    <key>CFBundleIconFile</key><string>icon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.video</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSLocalNetworkUsageDescription</key><string>To play streams from a server in your own network.</string>
</dict></plist>
EOF
# Without an Apple developer account: a local signature, which Apple chips require to run anything.
find "$app/Contents/Resources/libvlc" -name '*.dylib' -exec codesign --force --sign - {} +
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
zip="target/MijnIPTV-macos-$kind.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
echo "Klaar: $zip"
