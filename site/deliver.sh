#!/usr/bin/env bash
# Levert t.PulseTv aan Daylit, op t.pulsetv.ondaylit.nl: site/deliver.sh <testversie> <map>
# shortcut: alleen de testapp; de gewone versie is groter dan de 200 MB die in één pakket past, en losse
# downloads (`download=`) weigert Daylit voor deze site. Zoek daar iets op voor de volgende gewone versie.
# Nodig: Node 22 en een geaccepteerde sleutel in ~/.daylit/pulsetv.key. Uitleg: https://ota.ondaylit.nl/api/help
set -euo pipefail
version=$1 files=$2 here=$(cd "$(dirname "$0")" && pwd)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Geen testversie: $version"; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
push=${DAYLIT_PUSH:-$work/daylit-push.mjs}
[ -f "$push" ] || curl -fsS -o "$push" https://mijn.daylit.nl/downloads/daylit-push.mjs

mkdir -p "$work/package/site/download/$version"
cd "$work/package"
printf 'name=pulsetv\nversion=%s\nsite=pulsetv\n' "$version" > DEPLOY
cp "$here/deploy.sh" .
cp "$files"/{t.PulseTv-setup.exe,t.PulseTv-android.apk,t.mijn-iptv.exe} "site/download/$version/"
cp "$here"/{OpenSans-Regular.ttf,OpenSans-Semibold.ttf,icon.png} site/
sed "s/@VERSION@/$version/g" "$here/test.html" > site/index.html
echo "$version" > site/version.txt
if [ -n "${DRY_RUN:-}" ]; then cp -r . "$DRY_RUN"; else NODE_USE_ENV_PROXY=1 node "$push" pulsetv .; fi
