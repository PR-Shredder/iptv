#!/usr/bin/env bash
# Draait bij Daylit na een levering, op Test en na de knop ook op Productie; zie deliver.sh.
# De downloads van deze versie zet Daylit er al vóór dit script neer.
set -euo pipefail
W=${W:-/var/www/site}
[ -d "$W" ] || { echo "no $W in this container"; exit 1; }
owner=$(stat -c %U:%G "$W")
version=$(cat site/version.txt) test=$(cat site/test/version.txt)
previous=$(cat "$W/version.txt" 2>/dev/null || true)
if [ "${DAYLIT_STAGE:-}" = test ]; then
  # Here t.PulseTv comes first; the page for production is next to it.
  mv site/index.html site/live.html
  mv site/test/* site/
else
  rm -rf "$W/download/$test"
  test=none
fi
rm -rf site/test
# The version last, as from then on the app offers the update.
find site -type f ! -name version.txt | while read -r file; do install -D -m 644 "$file" "$W/${file#site/}"; done
find site -name version.txt | while read -r file; do install -m 644 "$file" "$W/${file#site/}"; done
# Whoever is still downloading the previous version can finish.
for dir in "$W"/download/*/; do
  name=$(basename "$dir")
  [[ $name =~ ^[0-9.]+$ && $name != "$version" && $name != "$test" && $name != "$previous" ]] || continue
  rm -rf "$dir"
  echo "removed $name"
done
chown -R "$owner" "$W"
find "$W" -type d -exec chmod 755 {} +
echo "PulseTv $version and $test in place"
