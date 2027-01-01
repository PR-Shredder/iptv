#!/usr/bin/env bash
# Zet een versie op pulsetv.ondaylit.nl: site/publish.sh <versie> <map met de bestanden>
# DAYLIT_PASSWORD is het wachtwoord voor de bestanden van de site, uit de welkomstmail van Daylit.
set -euo pipefail
version=$1 files=$2 here=$(dirname "$0")
server=https://pulsetv-files.ondaylit.nl site=https://pulsetv.ondaylit.nl
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Geen versie: $version"; exit 1; }
# Through a config on stdin, so that the password is not in the list of processes.
call() { printf 'header = "Authorization: Basic %s"\n' "$(printf 'pulsetv:%s' "${DAYLIT_PASSWORD:-}" | base64 -w0)" | curl -K - -fsS --retry 3 -m 600 "$@"; }
put() { call -T "$1" -o /dev/null "$server/$2"; curl -fsS --retry 3 -m 600 "$site/$2" | cmp - "$1"; echo "$2"; }

previous=$(curl -fsS --retry 3 "$site/version.txt")
for file in PulseTv-setup.exe PulseTv-windows-x64.zip PulseTv-macos.zip PulseTv-android.apk mijn-iptv.exe; do
  put "$files/$file" "download/$version/$file"
done
for file in OpenSans-Regular.ttf OpenSans-Semibold.ttf app.jpg icon.png; do put "$here/$file" "$file"; done
page=$(mktemp) number=$(mktemp)
sed "s/@VERSION@/$version/g" "$here/index.html" > "$page"
echo "$version" > "$number"
put "$page" index.html
# Last: from here on the app offers the update.
put "$number" version.txt

# There is room for about four versions; whoever is still downloading the previous one can finish.
for old in $(call "$server/download/?ls" | jq -r '.dirs[].href | rtrimstr("/")'); do
  [[ $old =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && $old != "$version" && $old != "$previous" ]] || continue
  call -X DELETE -o /dev/null "$server/download/$old"
  echo "removed $old"
done
