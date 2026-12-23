#!/usr/bin/env bash
# Checks that Grafana loaded every dashboard and that every panel query returns data.
# Expects the Compose stack to be running against the fake Discord.
set -euo pipefail

grafana=http://admin:admin@localhost:3000
guild=1100000000000000000
deadline=$((SECONDS + 150))

# Sends a panel query exactly as the dashboard does, with its variables filled in.
query() {
  local target=$1
  target=${target//'${datasource}'/prometheus}
  target=${target//'$guild'/$guild}
  target=${target//'$channel'/.*}
  curl -sS "$grafana/api/ds/query" -H 'Content-Type: application/json' \
    --data "{\"from\":\"now-5m\",\"to\":\"now\",\"queries\":[$target]}"
}

has_data() {
  jq -e '[.results[] | select(.error == null) | .frames[].data.values[]? | length] | add > 0' \
    >/dev/null 2>&1
}

for file in charts/guildmeter/dashboards/*.json; do
  uid=$(jq -r .uid "$file")
  until dashboard=$(curl -fsS "$grafana/api/dashboards/uid/$uid" 2>/dev/null); do
    ((SECONDS < deadline)) || { echo "dashboard $uid is not loaded"; exit 1; }
    sleep 2
  done
  while IFS=$'\t' read -r title target; do
    until result=$(query "$target") && has_data <<<"$result"; do
      ((SECONDS < deadline)) || { echo "$uid: no data for \"$title\": $result"; exit 1; }
      sleep 2
    done
    echo "ok  $uid: $title"
  done < <(jq -r '.dashboard.panels[] | .title as $t | .targets[]
    | "\($t)\t\(. + {intervalMs: 15000, maxDataPoints: 500} | tojson)"' <<<"$dashboard")
done
