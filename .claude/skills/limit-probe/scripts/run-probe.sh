#!/usr/bin/env bash
set -euo pipefail

if [ $# -lt 2 ]; then
  cat >&2 <<'USAGE'
usage: run-probe.sh <probe.rs> <command> [argument...]
       for example: run-probe.sh probe.rs cargo test --locked -p arteld --test limit_probe -- --nocapture
USAGE
  exit 2
fi

probe=$1
shift
project=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)
placed_probe=crates/arteld/tests/limit_probe.rs
command_group=

refuse() {
  echo "run-probe: $1" >&2
  exit 1
}

take_the_probe_away() {
  rm -f "$project/$placed_probe" "$output"
}

stop_the_command() {
  if [ -n "$command_group" ]; then
    kill -TERM -- "-$command_group" 2>/dev/null || true
    wait "$command_group" 2>/dev/null || true
  fi
  exit "$1"
}

run_and_keep_the_output() {
  cd "$project"
  "$@" 2>&1 | tee "$output"
}

if [ -e "$project/$placed_probe" ] || [ -L "$project/$placed_probe" ]; then
  refuse "$placed_probe is already in the project: another probe runs or was killed, look at it and delete it"
fi

output=$(mktemp)
trap 'rm -f "$output"' EXIT
(
  set -o noclobber
  : >"$project/$placed_probe"
) || refuse "$placed_probe cannot be written"
trap take_the_probe_away EXIT
cat "$probe" >"$project/$placed_probe" || refuse "the probe $probe cannot be read"
trap 'stop_the_command 129' HUP
trap 'stop_the_command 130' INT
trap 'stop_the_command 143' TERM

set -m
run_and_keep_the_output "$@" </dev/null &
command_group=$!
set +m
exit_code=0
wait "$command_group" || exit_code=$?
command_group=

if ! rows=$(LC_ALL=C grep -ao 'limit | .*' "$output"); then
  [ "$exit_code" -eq 0 ] || refuse "the command printed no row 'limit | ...' and ended with code $exit_code"
  refuse "the command passed and printed no row 'limit | ...': does it have --nocapture?"
fi
printf '\ntable of the probe:\n%s\n' "$rows"
exit "$exit_code"
