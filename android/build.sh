#!/usr/bin/env bash
# Bouwt target/mijn-iptv.apk. Zie README.md voor wat je nodig hebt.
# Gebruik: android/build.sh [aarch64|armv7|x86_64] ...   (standaard: aarch64)
set -euo pipefail
cd "$(dirname "$0")/.."
: "${ANDROID_HOME:?Zet ANDROID_HOME op de map van de Android-SDK}"
VLC=3.6.5
API=26
tools=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
platform=$(ls -d "$ANDROID_HOME"/platforms/android-* | sort -V | tail -1)
ndk=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
bin=$(echo "$ndk"/toolchains/llvm/prebuilt/*/bin)
target=${CARGO_TARGET_DIR:-target}
mkdir -p "$target"
target=$(cd "$target" && pwd)
export CARGO_TARGET_DIR=$target
vlc=$target/libvlc-android-$VLC
out=$target/apk

if [ ! -d "$vlc" ]; then
    curl -fL --retry 3 -o "$vlc.zip" "https://www.nuget.org/api/v2/package/VideoLAN.LibVLC.Android/$VLC"
    unzip -q "$vlc.zip" 'build/*' -d "$vlc.tmp"
    mv "$vlc.tmp" "$vlc"
fi

rm -rf "$out"
mkdir -p "$out"
for arch in "${@:-aarch64}"; do
    case $arch in
        aarch64) triple=aarch64-linux-android clang=$triple abi=arm64-v8a from=armv8 ;;
        armv7) triple=armv7-linux-androideabi clang=armv7a-linux-androideabi abi=armeabi-v7a from=armv7 ;;
        x86_64) triple=x86_64-linux-android clang=$triple abi=x86_64 from=x86_64 ;;
        *) echo "Onbekend: $arch" >&2; exit 1 ;;
    esac
    name=${triple//-/_}
    export "CC_$name=$bin/$clang$API-clang" "CXX_$name=$bin/$clang$API-clang++" "AR_$name=$bin/llvm-ar"
    export "CARGO_TARGET_$(echo "$name" | tr a-z A-Z)_LINKER=$bin/$clang$API-clang"
    cargo build --release --lib --target "$triple"
    mkdir -p "$out/lib/$abi"
    cp "$target/$triple/release/libmijn_iptv.so" "$vlc"/build/android-"$from"/*.so "$out/lib/$abi/"
done

"$tools/aapt2" compile --dir android/res -o "$out/res.zip"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
code=$(echo "$version" | awk -F. '{ print $1 * 10000 + $2 * 100 + $3 }')
manifest=android/AndroidManifest.xml
if [ -n "${PULSETV_TEST:-}" ]; then # An app of its own, next to the normal one; see site/test.sh.
    version=$PULSETV_TEST code=$((code * 1000 + ${PULSETV_TEST##*.})) manifest=$out/AndroidManifest.xml
    sed 's/package="nl.mijniptv.app"/package="nl.mijniptv.test"/; s/label="PulseTv"/label="t.PulseTv"/' android/AndroidManifest.xml > "$manifest"
fi
"$tools/aapt2" link --version-name "$version" --version-code "$code" -I "$platform/android.jar" --manifest "$manifest" -o "$out/unsigned.apk" "$out/res.zip"
(cd "$out" && zip -qr unsigned.apk lib)
"$tools/zipalign" -f 4 "$out/unsigned.apk" "$out/aligned.apk"

# Zelfde sleutel bij elke build, anders weigert Android een update over de vorige versie heen.
keystore=${MIJN_IPTV_KEYSTORE:-$HOME/.android/debug.keystore}
export MIJN_IPTV_KEYSTORE_PASSWORD=${MIJN_IPTV_KEYSTORE_PASSWORD:-android}
if [ ! -f "$keystore" ]; then
    mkdir -p "$(dirname "$keystore")"
    keytool -genkeypair -keystore "$keystore" -storepass:env MIJN_IPTV_KEYSTORE_PASSWORD -alias androiddebugkey \
        -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
fi
"$tools/apksigner" sign --ks "$keystore" --ks-pass env:MIJN_IPTV_KEYSTORE_PASSWORD --out "$target/mijn-iptv.apk" "$out/aligned.apk"
echo "Klaar: $target/mijn-iptv.apk"
