#!/usr/bin/env bash
set -euo pipefail

if [ $# -eq 0 ]; then
  echo "usage: tests/ubuntu.sh <command that runs tests> [argument...]" >&2
  exit 2
fi

container=artel-stage-acceptance
script=$(cd "$(dirname "${BASH_SOURCE[0]}")/../scripts" && pwd)/ubuntu.sh

command_failing_in_the_second_round='
  round=$(($(cat /tmp/round 2>/dev/null || echo 0) + 1))
  echo "$round" >/tmp/round
  echo "test steady ... ok"
  if [ "$round" -eq 2 ]; then
    echo "test flaky ... FAILED"
    echo "the reason of the failure"
    exit 1
  fi
  echo "test flaky ... ok"
'

passed() {
  echo "ok: $1"
}

fail() {
  echo "FAILED: $1" >&2
  exit 1
}

call() {
  exit_code=0
  output=$(bash "$script" "$@" 2>&1) || exit_code=$?
}

expect_exit_code() {
  [ "$exit_code" -eq "$1" ] || fail "$2: exit code $exit_code instead of $1, output: $output"
}

expect_output() {
  grep -qE "$1" <<<"$output" || fail "$2: no /$1/ in the output: $output"
}

expect_usage() {
  call "$@"
  expect_exit_code 2 "wrong arguments: $*"
  expect_output '^usage: ubuntu.sh up' "wrong arguments: $*"
}

expect_usage
expect_usage unknown
expect_usage run
expect_usage run-beside-group-zero
expect_usage repeat 3
expect_usage repeat many true
passed "wrong arguments show the usage"

call up
expect_exit_code 0 "up"
trap 'bash "$script" down' EXIT
expect_output '^Ubuntu 24\.04' "up"
expect_output '^cargo ' "up"
passed "up prepares Ubuntu 24.04 with cargo"

container_id=$(docker container inspect --format '{{.Id}}' "$container")
call up
expect_exit_code 1 "second up"
expect_output 'already exists' "second up"
[ "$(docker container inspect --format '{{.Id}} {{.State.Running}}' "$container")" = "$container_id true" ] ||
  fail "second up touched the first container"
passed "second up refuses and leaves the first container running"

call run whoami
[ "$output" = dev ] || fail "commands run as: $output"
call run touch /src/written-by-the-check
expect_exit_code 1 "writing to the repository"
expect_output 'Read-only file system' "writing to the repository"
passed "commands run as dev over a read-only repository"

call run true
expect_exit_code 0 "run true"
call run false
expect_exit_code 1 "run false"
call run sh -c 'exit 7'
expect_exit_code 7 "run exit 7"
passed "run returns the exit code of the command"

call run-beside-group-zero sh -c 'whoami; pwd; cut -d" " -f5 /proc/1/stat; exit 7'
expect_exit_code 7 "run-beside-group-zero"
[ "$output" = $'dev\n/src\n0' ] || fail "run-beside-group-zero: $output"
passed "run-beside-group-zero runs as dev next to a process whose group is 0"

call run printenv CARGO_PROFILE_DEV_DEBUG CARGO_PROFILE_TEST_DEBUG CARGO_INCREMENTAL
[ "$output" = $'0\n0\n0' ] || fail "build settings: $output"
passed "builds carry no debug information"

call repeat 3 sh -c "$command_failing_in_the_second_round"
expect_exit_code 1 "repeat with a failing round"
expect_output '^ *3 test steady \.\.\. ok$' "all rounds are done"
expect_output '^ *2 test flaky \.\.\. ok$' "passed rounds are counted"
expect_output '^ *1 test flaky \.\.\. FAILED$' "failed rounds are counted"
expect_output '^=== round 2 failed with exit code 1$' "the failed round is named"
expect_output '^the reason of the failure$' "the output of the failed round is shown"
passed "repeat finishes every round and shows the failed one"

call repeat 1 sh -c 'sleep 300 >/dev/null 2>&1 &'
expect_exit_code 1 "repeat with a process left"
expect_output '^=== processes left running$' "repeat with a process left"
expect_output 'sleep 300' "repeat with a process left"
call run pkill -x sleep
expect_exit_code 0 "stopping the process left"
passed "repeat refuses processes left running"

call run "$@"
expect_exit_code 0 "run $*"
expect_output '^test result: ok' "run $*"
call repeat 2 "$@"
expect_exit_code 0 "repeat 2 $*"
expect_output '^ *2 test .* \.\.\. ok$' "repeat 2 $*"
passed "the given tests pass once and in two rounds: $*"

call down
expect_exit_code 0 "down"
trap - EXIT
if docker container inspect "$container" >/dev/null 2>&1; then
  fail "down left the container"
fi
passed "down removes the container"
