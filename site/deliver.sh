#!/usr/bin/env bash
# Levert de site, de webversie en de app aan Daylit: site/deliver.sh <versie> <map>
# Dat komt op t.pulsetv.ondaylit.nl. Met 0.9.0 is het de gewone PulseTv, en zet de knop in Mijn Daylit die live.
# Met 0.9.0.1 is het t.PulseTv, en zet de knop alleen de site live. De webversie blijft op Test.
# shortcut: er past 200 MB in een pakket en het is al zo'n 190 MB; losse downloads (`download=`) weigert Daylit
# voor deze site. Zoek daar iets op als de app groeit.
# Nodig: Node 22, musl-tools, een geaccepteerde sleutel in ~/.daylit/pulsetv.key en de toegangscode voor de
# webversie in target/uitvoer/webcode.txt (die gaat alleen als sha256 mee). Uitleg: https://ota.ondaylit.nl/api/help
# Dezelfde versie nog eens leveren: PACKAGE=0.9.7.1, want Daylit wil een hoger nummer dan op Test staat.
set -euo pipefail
version=$1 files=$2 here=$(cd "$(dirname "$0")" && pwd)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(\.[0-9]+)?$ ]] || { echo "Geen versie: $version"; exit 1; }
t=${BASH_REMATCH[1]:+t.}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
push=${DAYLIT_PUSH:-$work/daylit-push.mjs}
[ -f "$push" ] || curl -fsS -o "$push" https://mijn.daylit.nl/downloads/daylit-push.mjs

mkdir -p "$work/package/site/download/$version"
cd "$work/package"
printf 'name=pulsetv\nversion=%s\nsite=pulsetv\n' "${PACKAGE:-$version}" > DEPLOY
cp "$here/deploy.sh" .
cp "$files/$t"{PulseTv-setup.exe,PulseTv-macos.zip,PulseTv-android.apk,mijn-iptv.exe} "site/download/$version/"
cp "$here"/{OpenSans-Regular.ttf,OpenSans-Semibold.ttf,icon.png} "$here"/slide-*.jpg site/
if [ -z "$t" ]; then
  sed "s/@VERSION@/$version/g" "$here/index.html" > site/index.html
else
cp "$here/index.html" site/live.html
# The same page, for t.PulseTv.
sed -e 's#PulseTv-setup.exe#t.PulseTv-setup.exe#; s#PulseTv-macos.zip#t.PulseTv-macos.zip#; s#PulseTv-android.apk#t.PulseTv-android.apk#; s#^<title>PulseTv#<title>t.PulseTv#; s#alt="">PulseTv</p>#alt="">t.PulseTv</p>#' \
  -e 's#<meta name="description"#<meta name="robots" content="noindex">\n&#' \
  -e "s#<p class=\"lead\">.*#<p class=\"lead\">Test version @VERSION@. It installs next to the normal PulseTv, with its own playlists, and can have bugs.</p>#; s/@VERSION@/$version/g" \
  "$here/index.html" > site/index.html
fi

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
