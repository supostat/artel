#!/usr/bin/env bash
set -euo pipefail

if [ $# -eq 0 ]; then
  cat >&2 <<'USAGE'
usage: run-probe.sh <command that runs the example in the project> [argument...]
       for example: cargo test --locked -p arteld --test limit_probe -- --nocapture
USAGE
  exit 2
fi

skill=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
project=$(cd "$skill/../../.." && pwd)
longest_wait_in_seconds=20
heading_of_the_table="table of the probe:"
export WORKSPACE
WORKSPACE=$(cd "$(mktemp -d)" && pwd -P)
trap clean_up EXIT

clean_up() {
  if command_started; then
    kill "$(cat "$WORKSPACE/command.pid")" 2>/dev/null || true
  fi
  rm -rf "$WORKSPACE"
}

passed() {
  echo "ok: $1"
}

fail() {
  echo "FAILED: $1" >&2
  exit 1
}

call() {
  exit_code=0
  output=$(cd "$WORKSPACE" && bash "$copy_of_the_script" "$@" 2>&1) || exit_code=$?
}

table() {
  sed -n "/^$heading_of_the_table\$/,\$p" <<<"$output" | sed 1d
}

expect_exit_code() {
  [ "$exit_code" -eq "$1" ] || fail "$2: exit code $exit_code instead of $1, output: $output"
}

expect_output() {
  grep -qF -- "$1" <<<"$output" || fail "$2: no '$1' in the output: $output"
}

expect_table() {
  [ "$(table)" = "$1" ] || fail "$2: another table in the output: $output"
}

expect_command_not_run() {
  [ ! -e "$WORKSPACE/command-was-run" ] || fail "$1: the command was run"
}

expect_probe_taken_away() {
  [ ! -e "$placed_probe" ] || fail "$1: the probe stayed in the project"
  cmp "$WORKSPACE/original.rs" "$probe" || fail "$1: the probe of the caller changed"
}

wait_until() {
  local awaited=$1
  shift
  SECONDS=0
  until "$@"; do
    [ "$SECONDS" -lt "$longest_wait_in_seconds" ] || fail "$awaited did not happen"
    sleep 0.1
  done
}

command_started() {
  [ -s "$WORKSPACE/command.pid" ]
}

command_ended() {
  ! kill -0 "$(cat "$WORKSPACE/command.pid")" 2>/dev/null
}

write_command() {
  {
    echo '#!/usr/bin/env bash'
    cat
  } >"$WORKSPACE/$1"
  chmod +x "$WORKSPACE/$1"
}

repository=$WORKSPACE/repository
copy_of_the_script=$repository/.claude/skills/limit-probe/scripts/run-probe.sh
placed_probe=$repository/crates/arteld/tests/limit_probe.rs
probe="$WORKSPACE/a probe.rs"
mkdir -p "$repository/.claude/skills/limit-probe" "$repository/crates/arteld/tests"
cp -R "$skill/scripts" "$repository/.claude/skills/limit-probe/scripts"
echo 'fn probe() {}' >"$probe"
cp "$probe" "$WORKSPACE/original.rs"

write_command leave-a-mark <<'COMMAND'
touch "$WORKSPACE/command-was-run"
echo "limit | a | b | c"
COMMAND

call
expect_exit_code 2 "no arguments"
expect_output 'usage: run-probe.sh <probe.rs> <command> [argument...]' "no arguments"
call "$probe"
expect_exit_code 2 "no command"
expect_output 'usage: run-probe.sh' "no command"
expect_probe_taken_away "no command"
passed "fewer than two arguments show the usage"

call "$WORKSPACE/absent.rs" "$WORKSPACE/leave-a-mark"
expect_exit_code 1 "absent probe"
expect_output "$WORKSPACE/absent.rs" "absent probe"
expect_command_not_run "absent probe"
expect_probe_taken_away "absent probe"
passed "an absent probe is refused before the command"

unreadable_probe=$WORKSPACE/unreadable.rs
cp "$probe" "$unreadable_probe"
chmod 000 "$unreadable_probe"
call "$unreadable_probe" "$WORKSPACE/leave-a-mark"
expect_exit_code 1 "unreadable probe"
expect_output "$unreadable_probe" "unreadable probe"
expect_command_not_run "unreadable probe"
expect_probe_taken_away "unreadable probe"
passed "an unreadable probe leaves nothing in the project"

echo "someone else's" >"$placed_probe"
call "$probe" "$WORKSPACE/leave-a-mark"
expect_exit_code 1 "a probe that is already in the project"
expect_output 'crates/arteld/tests/limit_probe.rs' "a probe that is already in the project"
expect_command_not_run "a probe that is already in the project"
[ "$(cat "$placed_probe")" = "someone else's" ] || fail "the file of someone else changed"
rm "$placed_probe"
passed "a probe that is already in the project is left alone"

write_command compare-and-fail <<'COMMAND'
[ "$PWD" = "$WORKSPACE/repository" ] || exit 3
cmp crates/arteld/tests/limit_probe.rs "$WORKSPACE/original.rs" || exit 4
[ "$1" = "an argument with spaces" ] || exit 5
echo "printed by the command"
echo "printed as an error" >&2
echo "limit | kill -9 | nothing | no"
exit 7
COMMAND
call "a probe.rs" "$WORKSPACE/compare-and-fail" "an argument with spaces"
expect_exit_code 7 "the command in the project"
expect_output 'printed by the command' "the command in the project"
expect_output 'printed as an error' "the command in the project"
passed "the command runs in the project beside the probe, its output and its code come back"

expect_table 'limit | kill -9 | nothing | no' "a command that failed after a row"
expect_probe_taken_away "a command that failed"
passed "a command that fails keeps its rows and leaves no probe"

write_command print-rows <<'COMMAND'
echo "running 2 tests"
echo "test without_an_attack ... limit | kill -9 | ничего | нет"
echo "ok"
echo "limit | удалить | b"
echo "a limit without a row"
COMMAND
call "$probe" "$WORKSPACE/print-rows"
expect_exit_code 0 "rows among other output"
expect_table 'limit | kill -9 | ничего | нет
limit | удалить | b' "rows among other output"
expect_probe_taken_away "a command that passed"
passed "rows are gathered at the end, those glued to the name of a test too"

call "$probe" true
expect_exit_code 1 "a command without rows"
expect_output 'printed no row' "a command without rows"
expect_output '--nocapture' "a command without rows"
expect_probe_taken_away "a command without rows"
passed "a command without rows fails even if it passed"

write_command hang <<'COMMAND'
echo "limit | a | b | c"
sleep 600 &
echo $! >"$WORKSPACE/command.pid"
wait
COMMAND
bash "$copy_of_the_script" "$probe" "$WORKSPACE/hang" >"$WORKSPACE/output-of-the-stopped" 2>&1 &
stopped=$!
wait_until "the start of the command" command_started
[ -e "$placed_probe" ] || fail "the probe is not in the project while the command runs"
kill -TERM "$stopped"
exit_code=0
wait "$stopped" || exit_code=$?
output=$(cat "$WORKSPACE/output-of-the-stopped")
expect_exit_code 143 "TERM"
expect_probe_taken_away "TERM"
wait_until "the end of the stopped command" command_ended
rm "$WORKSPACE/command.pid"
passed "TERM ends the command and leaves no probe"

exit_code=0
output=$(bash "$skill/scripts/run-probe.sh" "$skill/example.rs" "$@" 2>&1) || exit_code=$?
expect_exit_code 0 "the example"
[ ! -e "$project/crates/arteld/tests/limit_probe.rs" ] || fail "the example stayed in the project"
nothing='ничего (исход и шаги задачи, запуски агентов, принятые настройки)'
expected_rows="limit | kill -9 и старт | $nothing | нет
limit | step_approved в журнале, опись и отметка конца удалены, kill -9 | $nothing | web/journal
limit | то же, человек ответил accept | задача закрыта: done | web/journal"
[ "$(table | LC_ALL=C sort)" = "$(LC_ALL=C sort <<<"$expected_rows")" ] ||
  fail "the example gave another table: $output"
passed "the example sees what took force and what did not"
