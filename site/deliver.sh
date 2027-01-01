#!/usr/bin/env bash
# Levert de site, de webversie en t.PulseTv aan Daylit: site/deliver.sh <testversie> <map>
# Dat komt op t.pulsetv.ondaylit.nl. De knop in Mijn Daylit zet de site en de webversie ook live, t.PulseTv niet.
# shortcut: de gewone versie van de app is groter dan de 200 MB die in één pakket past, en losse
# downloads (`download=`) weigert Daylit voor deze site. Zoek daar iets op voor de volgende gewone versie.
# Nodig: Node 22, musl-tools, een geaccepteerde sleutel in ~/.daylit/pulsetv.key en de toegangscode voor de
# webversie in target/uitvoer/webcode.txt (die gaat alleen als sha256 mee). Uitleg: https://ota.ondaylit.nl/api/help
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
cp "$files"/{t.PulseTv-setup.exe,t.PulseTv-macos.zip,t.PulseTv-android.apk,t.mijn-iptv.exe} "site/download/$version/"
cp "$here"/{OpenSans-Regular.ttf,OpenSans-Semibold.ttf,icon.png} "$here"/slide-*.jpg site/
cp "$here/index.html" site/live.html
# The same page, for t.PulseTv.
sed -e 's#PulseTv-setup.exe#t.PulseTv-setup.exe#; s#PulseTv-macos.zip#t.PulseTv-macos.zip#; s#PulseTv-android.apk#t.PulseTv-android.apk#; s#^<title>PulseTv#<title>t.PulseTv#; s#alt="">PulseTv</p>#alt="">t.PulseTv</p>#' \
  -e 's#<meta name="description"#<meta name="robots" content="noindex">\n&#' \
  -e "s#<p class=\"lead\">.*#<p class=\"lead\">Test version @VERSION@. It installs next to the normal PulseTv, with its own playlists, and can have bugs.</p>#; s/@VERSION@/$version/g" \
  "$here/index.html" > site/index.html

web=${WEB_TARGET:-$here/../web/target}
(cd "$here/../web" && CARGO_TARGET_DIR=$web cargo build --release --locked --target x86_64-unknown-linux-musl)
mkdir web
cp "$web/x86_64-unknown-linux-musl/release/pulsetv-web" "$here/../web/nginx.conf" web/
code=$(tr -d '\n' < "$here/../target/uitvoer/webcode.txt" | sha256sum | cut -c1-64)
sed "s/@CODE@/$code/" "$here/../web/pulsetv-web.service" > web/pulsetv-web.service
cp -r "$here/../web/page" site/web
# Browsers keep scripts for a week, so a new version needs a new address.
sed -i "s/app\.\(js\|css\)\"/app.\1?$(date +%s)\"/" site/web/index.html
echo "$version" > site/version.txt
if [ -n "${DRY_RUN:-}" ]; then cp -r . "$DRY_RUN"; else NODE_USE_ENV_PROXY=1 node "$here/push.mjs" "$push" pulsetv .; fi
