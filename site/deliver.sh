#!/usr/bin/env bash
# Levert de site met de apps aan Daylit: site/deliver.sh <versie> <map> <testversie> <map>
# Dit komt alleen op Test. Naar productie gaat het met de knop in Mijn Daylit.
# Nodig: Node 18 en een geaccepteerde sleutel in ~/.daylit/pulsetv.key. Uitleg: https://ota.ondaylit.nl/api/help
set -euo pipefail
version=$1 files=$2 test=$3 test_files=$4 here=$(cd "$(dirname "$0")" && pwd)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && $test =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Geen versie: $version of $test"; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
push=${DAYLIT_PUSH:-$work/daylit-push.mjs}
[ -f "$push" ] || curl -fsS -o "$push" https://mijn.daylit.nl/downloads/daylit-push.mjs

stores=()
mkdir -p "$work/package/site/test"
cd "$work/package"
printf 'name=pulsetv\nversion=%s\nsite=pulsetv\n' "$test" > DEPLOY
store() { # A large file goes to Daylit once; the package only names it.
  [ -n "${DRY_RUN:-}" ] || { node "$push" file pulsetv "$1" & stores+=($!); }
  echo "download=$2 $(sha256sum "$1" | cut -c1-64)" >> DEPLOY
}
for file in PulseTv-setup.exe PulseTv-windows-x64.zip PulseTv-macos.zip PulseTv-android.apk mijn-iptv.exe; do store "$files/$file" "download/$version/$file"; done
for file in t.PulseTv-setup.exe t.PulseTv-android.apk t.mijn-iptv.exe; do store "$test_files/$file" "download/$test/$file"; done
# Daylit takes minutes to check a file, so they all go at once.
for store in "${stores[@]}"; do wait "$store"; done
cp "$here/deploy.sh" .
cp "$here"/{OpenSans-Regular.ttf,OpenSans-Semibold.ttf,app.jpg,icon.png} site/
sed "s/@VERSION@/$version/g" "$here/index.html" > site/index.html
sed "s/@VERSION@/$test/g" "$here/test.html" > site/test/index.html
echo "$version" > site/version.txt
echo "$test" > site/test/version.txt
if [ -n "${DRY_RUN:-}" ]; then cp -r . "$DRY_RUN"; else node "$push" pulsetv .; fi
