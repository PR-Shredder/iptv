#!/usr/bin/env bash
# Draait bij Daylit na een levering van t.PulseTv; zie deliver.sh.
set -euo pipefail
W=${W:-/var/www/site}
# The live site is for the normal PulseTv: the button changes nothing there.
[ "${DAYLIT_STAGE:-}" = test ] || { echo "t.PulseTv is only for Test, nothing changed"; exit 0; }
[ -d "$W" ] || { echo "no $W in this container"; exit 1; }
owner=$(stat -c %U:%G "$W")
version=$(cat site/version.txt)
previous=$(cat "$W/version.txt" 2>/dev/null || true)
# The version last, as from then on the app offers the update.
find site -type f ! -name version.txt | while read -r file; do install -D -m 644 "$file" "$W/${file#site/}"; done
install -m 644 site/version.txt "$W/version.txt"
# Whoever is still downloading the previous version can finish.
for dir in "$W"/download/*/; do
  name=$(basename "$dir")
  [[ $name =~ ^[0-9.]+$ && $name != "$version" && $name != "$previous" ]] || continue
  rm -rf "$dir"
  echo "removed $name"
done
chown -R "$owner" "$W"
find "$W" -type d -exec chmod 755 {} +
echo "t.PulseTv $version in place"
