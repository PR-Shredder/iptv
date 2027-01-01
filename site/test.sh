#!/usr/bin/env bash
# Maakt op Linux een testversie, t.PulseTv, voor Windows en Android: site/test.sh <nummer>
# Het nummer komt achter de versie uit Cargo.toml (0.8.1 en 2 wordt 0.8.1.2) en moet elke keer hoger zijn.
# De Mac-versie komt van GitHub: start daar de workflow macOS met dezelfde versie en zet de zip erbij.
# Nodig: mingw-w64, nsis en wat android/build.sh vraagt, met MIJN_IPTV_KEYSTORE voor de echte sleutel.
set -euo pipefail
cd "$(dirname "$0")/.."
VLC=3.0.24
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export PULSETV_TEST="$version.${1:?Geef een nummer}"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}
out=$CARGO_TARGET_DIR/test vlc=$CARGO_TARGET_DIR/libvlc-windows-$VLC
rm -rf "$out"
mkdir -p "$out/files" "$out/app"

android/build.sh aarch64 armv7
mv "$CARGO_TARGET_DIR/mijn-iptv.apk" "$out/files/t.PulseTv-android.apk"

cargo build --release --target x86_64-pc-windows-gnu
if [ ! -d "$vlc" ]; then
  curl -fL --retry 3 -o "$vlc.zip" "https://api.nuget.org/v3-flatcontainer/videolan.libvlc.windows/$VLC/videolan.libvlc.windows.$VLC.nupkg"
  unzip -q "$vlc.zip" 'build/x64/*' -d "$vlc.tmp"
  mv "$vlc.tmp" "$vlc"
fi
cp "$CARGO_TARGET_DIR/x86_64-pc-windows-gnu/release/mijn-iptv.exe" "$out/app/"
cp -r "$vlc/build/x64" "$out/app/libvlc"
cp "$out/app/mijn-iptv.exe" "$out/files/t.mijn-iptv.exe"
makensis -V2 -DNAME=t.PulseTv -DVERSION="$version" -DFOURTH="$1" -DSOURCE="$out/app" -DOUTPUT="$out/files/t.PulseTv-setup.exe" windows/setup.nsi
echo "Klaar. Op de site zetten: site/deliver.sh $PULSETV_TEST $out/files"
