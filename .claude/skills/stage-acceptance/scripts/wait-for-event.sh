#!/usr/bin/env bash
set -euo pipefail

if [ $# -ne 4 ] || ! [[ $2 =~ ^[0-9]+$ && $4 =~ ^[1-9][0-9]*$ ]]; then
  cat >&2 <<'USAGE'
usage: wait-for-event.sh <stand> <number of the last seen event> <event> <seconds>
       <event> is an extended regular expression that starts with the name of the event,
       for example: 'attention_raised .*provider_unavailable'
USAGE
  exit 2
fi

stand=$1
last_seen_event=$2
event=$3
seconds_to_wait=$4

feed=$(mktemp)
trap 'rm -f "$feed"' EXIT

event_happened() {
  "$stand/artel" feed --project demo --after "$last_seen_event" >"$feed" 2>&1 || true
  grep -qE "^[^ ]+ [^ ]+ ($event)" "$feed"
}

SECONDS=0
until event_happened; do
  if [ "$SECONDS" -ge "$seconds_to_wait" ]; then
    cat "$feed"
    echo "no event /$event/ in $seconds_to_wait s" >&2
    exit 1
  fi
  sleep 1
done
cat "$feed"
