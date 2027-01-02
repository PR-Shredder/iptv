#!/usr/bin/env bash
# Draait als root bij Daylit na een levering, op Test en na de knop ook op Productie; zie deliver.sh.
set -euo pipefail
W=${W:-/var/www/site}
[ -d "$W" ] || { echo "no $W in this container"; exit 1; }
owner=$(stat -c %U:%G "$W")
previous=$(cat "$W/version.txt" 2>/dev/null || true)
release=
if [ ! -f site/live.html ]; then
  # The normal version, with its downloads.
  release=1
  version=$(cat site/version.txt)
  if [ "${DAYLIT_STAGE:-}" = test ]; then
    # On Test version.txt belongs to t.PulseTv, which would look for its own files.
    rm site/version.txt
    sed -i "s#<p class=\"lead\">.*#<p class=\"lead\">This is PulseTv $version as it will go live.</p>#; s#<meta name=\"description\"#<meta name=\"robots\" content=\"noindex\">\n\&#" site/index.html
  fi
elif [ "${DAYLIT_STAGE:-}" = test ]; then
  rm site/live.html
  version=$(cat site/version.txt)
else
  # t.PulseTv is only for Test. The downloads of the normal version stay as they are; only the page is new.
  [ -n "$previous" ] || { echo "no version.txt on the live site"; exit 1; }
  version=$previous
  rm -rf site/download site/version.txt
  sed "s/@VERSION@/$version/g" site/live.html > site/index.html
  rm site/live.html
  # Recording came in 0.8.
  [[ $version != 0.7.* ]] || sed -i '/Records live TV/d' site/index.html
fi

# The web version is only for Test for now; the normal page there shows what goes live, so without it.
if [ -n "$release" ] || [ "${DAYLIT_STAGE:-}" != test ]; then
  rm -rf web site/web
  sed -i '/href="web\/"/d' site/index.html
fi
# Its server listens on this machine only, nginx passes /api/ on to it.
if [ -d web ] && [ -z "${DRY_RUN:-}" ]; then
  install -D -m 755 web/pulsetv-web /opt/pulsetv-web/pulsetv-web.new
  mv /opt/pulsetv-web/pulsetv-web.new /opt/pulsetv-web/pulsetv-web
  install -m 644 web/pulsetv-web.service /etc/systemd/system/pulsetv-web.service
  install -m 644 web/nginx.conf /etc/nginx/pulsetv-web.inc
  conf=$(readlink -f /etc/nginx/sites-available/site.conf)
  if ! grep -q pulsetv-web.inc "$conf"; then
    cp "$conf" /tmp/site.conf.old
    sed -i '0,/^\s*location \/ {/s||include /etc/nginx/pulsetv-web.inc;\n&|' "$conf"
    nginx -t 2>/tmp/nginx.txt && grep -q pulsetv-web.inc "$conf" || { cp /tmp/site.conf.old "$conf"; echo "nginx refused: $(tail -c 250 /tmp/nginx.txt)"; exit 1; }
  fi
  systemctl daemon-reload
  systemctl enable -q pulsetv-web
  systemctl restart pulsetv-web
  nginx -t 2>/tmp/nginx.txt || { echo "nginx refused: $(tail -c 250 /tmp/nginx.txt)"; exit 1; }
  systemctl reload nginx
  for _ in 1 2 3 4 5; do
    sleep 1
    answer=$(curl -s -o /dev/null -w '%{http_code}' -d '{}' http://127.0.0.1:8095/api/check || true)
    [ "$answer" != 401 ] || break
  done
  [ "$answer" = 401 ] || { echo "web server answers $answer: $(journalctl -u pulsetv-web -n 4 -o cat | tr '\n' ' ' | tail -c 250)"; exit 1; }
fi

# Whoever is still downloading the previous version can finish. Before the new files, as the site holds about 1 GB.
if [ -n "$release" ] || [ "${DAYLIT_STAGE:-}" = test ]; then
  for dir in "$W"/download/*/; do
    name=$(basename "$dir")
    [[ $name =~ ^[0-9.]+$ && $name != "$version" && $name != "$previous" ]] || continue
    rm -rf "$dir"
    echo "removed $name"
  done
fi

# The version last, as from then on the app offers the update.
find site -type f ! -name version.txt ! -path site/index.html | while read -r file; do install -D -m 644 "$file" "$W/${file#site/}"; done
install -m 644 site/index.html "$W/index.html"
[ ! -f site/version.txt ] || install -m 644 site/version.txt "$W/version.txt"
chown -R "$owner" "$W"
find "$W" -type d -exec chmod 755 {} +
echo "PulseTv $version in place"
