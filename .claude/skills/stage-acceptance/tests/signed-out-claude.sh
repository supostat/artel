#!/usr/bin/env bash
set -euo pipefail

scripts=$(cd "$(dirname "${BASH_SOURCE[0]}")/../scripts" && pwd)
workspace=$(cd "$(mktemp -d /tmp/artel-acceptance.XXXXXX)" && pwd -P)
stand=$workspace/stand
daemon=

passed() {
  echo "ok: $1"
}

fail() {
  echo "FAILED: $1" >&2
  [ ! -s "$workspace/daemon.log" ] || cat "$workspace/daemon.log" >&2
  exit 1
}

daemon_runs() {
  [ -n "$daemon" ] && kill -0 "$daemon" 2>/dev/null
}

clean_up() {
  if daemon_runs; then
    kill "$daemon"
    wait "$daemon" || true
  fi
  if [ -d "$stand" ]; then
    bash "$scripts/stand.sh" remove "$stand"
  fi
  rm -rf "$workspace"
}
trap clean_up EXIT

sign_in_of_the_user() {
  claude auth status 2>/dev/null | grep '"loggedIn"' || true
}

daemon_answers() {
  "$stand/artel" project list >/dev/null 2>&1
}

wait_until_the_daemon_answers() {
  local seconds_waited=0
  until daemon_answers; do
    daemon_runs || fail "the daemon ended before it answered"
    [ "$seconds_waited" -lt 30 ] || fail "the daemon does not answer"
    sleep 1
    seconds_waited=$((seconds_waited + 1))
  done
}

accept_what_arteld_asks_about() {
  local item
  "$stand/artel" attention list >"$workspace/attention"
  item=$(awk -F '\t' -v subject="$1" '$1 == subject { sub(/^item /, "", $2); print $2 }' "$workspace/attention")
  [ -n "$item" ] || fail "arteld asks nothing about $1: $(cat "$workspace/attention")"
  "$stand/artel" attention answer "$1" "$item" --option accept
}

sign_in_before=$(sign_in_of_the_user)
[ -n "$sign_in_before" ] || fail "claude auth status does not tell whether the user is signed in"

bash "$scripts/stand.sh" create "$stand"
passed "the stand is created with the real adapter"

"$stand/arteld" >"$workspace/daemon.log" 2>&1 &
daemon=$!
wait_until_the_daemon_answers
passed "arteld starts on the settings of the stand"

accept_what_arteld_asks_about settings
accept_what_arteld_asks_about demo/journal
[ -z "$("$stand/artel" attention list)" ] || fail "arteld still asks: $("$stand/artel" attention list)"
passed "arteld asks about the settings and the journal at its first start"

"$stand/artel" task create demo one "Say hello in one sentence"
bash "$scripts/wait-for-event.sh" "$stand" 0 'attention_raised .*"sign_in_required"' 60 >"$workspace/feed" ||
  fail "no item about the sign-in: $(cat "$workspace/feed")"
[ "$(grep -c ' turn_started ' "$workspace/feed")" -eq 1 ] ||
  fail "a signed-out agent took more than one turn: $(cat "$workspace/feed")"
"$stand/artel" attention list >"$workspace/attention"
grep -q 'sign_in_required' "$workspace/attention" || fail "the item is not in the attention queue"
passed "a signed-out Claude asks for the sign-in after one turn"

if bash "$scripts/stand.sh" remove "$stand" >"$workspace/refusal" 2>&1; then
  fail "remove did not refuse while the daemon runs"
fi
grep -q 'stop the daemon' "$workspace/refusal" || fail "remove refused for another reason: $(cat "$workspace/refusal")"
daemon_answers || fail "remove touched the running daemon"
passed "remove refuses while arteld runs"

kill "$daemon"
wait "$daemon" || fail "arteld ended with exit code $?"
daemon=
if pgrep -f "^node $stand/adapter" >/dev/null; then
  fail "the agent outlived the daemon"
fi
passed "arteld stops together with its agent"

bash "$scripts/stand.sh" remove "$stand"
[ ! -e "$stand" ] || fail "remove left the stand"
passed "the stand is removed"

[ "$(sign_in_of_the_user)" = "$sign_in_before" ] || fail "the sign-in of the user changed"
passed "the sign-in of the user is the same: $sign_in_before"
