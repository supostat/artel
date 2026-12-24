#!/usr/bin/env bash
set -euo pipefail

skill=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
export WORKSPACE
WORKSPACE=$(cd "$(mktemp -d)" && pwd -P)
trap 'rm -rf "$WORKSPACE"' EXIT

passed() {
  echo "ok: $1"
}

fail() {
  echo "FAILED: $1" >&2
  exit 1
}

call() {
  local script=$1
  shift
  exit_code=0
  output=$(bash "$repository/.claude/skills/stage-acceptance/scripts/$script" "$@" 2>&1) || exit_code=$?
}

expect_exit_code() {
  [ "$exit_code" -eq "$1" ] || fail "$2: exit code $exit_code instead of $1, output: $output"
}

expect_output() {
  grep -qF -- "$1" <<<"$output" || fail "$2: no '$1' in the output: $output"
}

expect_in_file() {
  grep -qF -- "$1" "$2" || fail "$3: no '$1' in $2: $(cat "$2")"
}

write_program() {
  mkdir -p "$(dirname "$1")"
  {
    echo '#!/usr/bin/env bash'
    cat
  } >"$1"
  chmod +x "$1"
}

repository=$WORKSPACE/repository
mkdir -p "$repository/.claude/skills/stage-acceptance"
cp -R "$skill/scripts" "$repository/.claude/skills/stage-acceptance/scripts"
git -C "$repository" init --quiet

write_program "$WORKSPACE/bin/npm" <<'PROGRAM'
echo "$*" >"$WORKSPACE/npm-arguments"
[ ! -e "$WORKSPACE/npm-is-broken" ]
PROGRAM

write_program "$WORKSPACE/bin/claude" <<'PROGRAM'
signed_in=$CLAUDE_CONFIG_DIR/signed-in
case "$*" in
  "auth logout")
    if [ -e "$WORKSPACE/logout-is-broken" ]; then
      echo "logout failed" >&2
      exit 1
    fi
    rm -f "$signed_in"
    ;;
  "auth status")
    if [ -e "$signed_in" ]; then
      printf '{\n  "loggedIn": true\n}\n'
    else
      printf '{\n  "loggedIn": false\n}\n'
      exit 1
    fi
    ;;
esac
PROGRAM
export PATH="$WORKSPACE/bin:$PATH"

stand="$WORKSPACE/stand with a space"

call stand.sh
expect_exit_code 2 "stand.sh without arguments"
expect_output 'usage: stand.sh create <directory>' "stand.sh without arguments"
call stand.sh destroy "$stand"
expect_exit_code 2 "unknown subcommand"
call wait-for-event.sh "$stand" 0 turn_ended
expect_exit_code 2 "wait-for-event.sh without the seconds"
expect_output 'usage: wait-for-event.sh' "wait-for-event.sh without the seconds"
passed "wrong arguments show the usage"

call stand.sh create "$stand"
expect_exit_code 1 "create without built programs"
expect_output 'is not built' "create without built programs"
[ ! -e "$stand" ] || fail "create without built programs left the directory"
passed "create refuses without built artel and arteld"

write_program "$repository/target/debug/arteld" </dev/null
write_program "$repository/target/debug/artel" <<'PROGRAM'
trap '' PIPE
shift 2
case $1 in
  project)
    [ -e "$WORKSPACE/daemon-runs" ] && exit 0
    echo "artel: arteld is not running: nothing listens on the socket" >&2
    exit 1
    ;;
  feed)
    echo "$*" >"$WORKSPACE/feed-arguments"
    echo read >>"$WORKSPACE/feed-readings"
    echo 'demo/8 2026-12-24T10:00:00Z task_created title="turn_ended is only a title" task=1'
    if [ "$(wc -l <"$WORKSPACE/feed-readings")" -ge 2 ]; then
      echo 'demo/9 2026-12-24T10:00:01Z turn_ended task=1'
      for number in $(seq 10 5000); do
        echo "demo/$number 2026-12-24T10:00:02Z tool_call task=1" || exit 1
      done
    fi
    ;;
esac
PROGRAM

mkdir "$stand"
echo "someone else's" >"$stand/file"
call stand.sh create "$stand"
expect_exit_code 1 "create over a directory"
[ "$(ls -A "$stand")" = file ] || fail "create changed a directory that existed"
expect_in_file "someone else's" "$stand/file" "create over a directory"
passed "create refuses a directory that exists"

for command in close-network open-network remove; do
  call stand.sh "$command" "$stand"
  expect_exit_code 1 "$command of a directory without the mark"
  expect_output 'is not a stand of the acceptance' "$command of a directory without the mark"
  [ "$(ls -A "$stand")" = file ] || fail "$command changed a directory without the mark"
done
rm -r "$stand"
passed "the other commands refuse a directory without the mark"

touch "$WORKSPACE/npm-is-broken"
call stand.sh create "$stand"
expect_exit_code 1 "create with a broken npm"
[ ! -e "$stand" ] || fail "create with a broken npm left the directory"
rm "$WORKSPACE/npm-is-broken"
passed "create that fails leaves nothing"

call stand.sh create "$stand"
expect_exit_code 0 "create"
expect_output "sign in: CLAUDE_CONFIG_DIR=$(printf %q "$stand/claude-profile") claude auth login" "create"
expect_in_file "\"CLAUDE_CONFIG_DIR=$stand/claude-profile\"" "$stand/config/config.toml" "create"
expect_in_file "\"CLAUDE_CODE_EXECUTABLE=$WORKSPACE/bin/claude\"" "$stand/config/config.toml" "create"
expect_in_file "path = \"$stand/demo\"" "$stand/config/config.toml" "create"
expect_in_file '"autoMemoryEnabled": false' "$stand/claude-profile/settings.json" "create"
[ "$(grep -c '^\[\[step\]\]$' "$stand/data/workflows/one.toml")" -eq 1 ] || fail "the workflow is not of one step"
[ "$(git -C "$stand/demo" log --format=%s)" = "Start the stream" ] || fail "the demo repository has no commit"
[ -z "$(git -C "$stand/demo" status --porcelain)" ] || fail "the demo repository is not clean"
passed "create writes the settings, the profile, the repository and the workflow"

expect_in_file "@agentclientprotocol/claude-agent-acp@0.119.2" "$WORKSPACE/npm-arguments" "the adapter"
expect_in_file "--ignore-scripts" "$WORKSPACE/npm-arguments" "the adapter"
passed "the version of the adapter is pinned"

cp "$stand/config/config.toml" "$WORKSPACE/open.toml"
call stand.sh close-network "$stand"
expect_exit_code 0 "close-network"
sed 's|\["env", |["env", "HTTPS_PROXY=http://127.0.0.1:9", "HTTP_PROXY=http://127.0.0.1:9", |' \
  "$WORKSPACE/open.toml" >"$WORKSPACE/closed.toml"
cmp "$WORKSPACE/closed.toml" "$stand/config/config.toml" || fail "close-network changed more than the agent command"
call stand.sh close-network "$stand"
expect_exit_code 0 "second close-network"
cmp "$WORKSPACE/closed.toml" "$stand/config/config.toml" || fail "second close-network changed the settings"
passed "close-network points only the agent at a closed port, once"

call stand.sh open-network "$stand"
expect_exit_code 0 "open-network"
cmp "$WORKSPACE/open.toml" "$stand/config/config.toml" || fail "open-network did not restore the settings"
call stand.sh open-network "$stand"
expect_exit_code 0 "second open-network"
cmp "$WORKSPACE/open.toml" "$stand/config/config.toml" || fail "second open-network changed the settings"
passed "open-network restores the settings byte for byte"

call wait-for-event.sh "$stand" 7 turn_ended 20
expect_exit_code 0 "an event that comes"
expect_output 'demo/9 2026-12-24T10:00:01Z turn_ended task=1' "an event that comes"
expect_output 'demo/5000 ' "an event that comes"
expect_in_file "feed --project demo --after 7" "$WORKSPACE/feed-arguments" "an event that comes"
[ "$(wc -l <"$WORKSPACE/feed-readings")" -eq 2 ] || fail "the event was not found at the second reading"
if grep -q 'Broken pipe' <<<"$output"; then
  fail "the feed was cut while it was read"
fi
passed "wait-for-event returns the whole feed once the event comes"

call wait-for-event.sh "$stand" 7 task_closed 1
expect_exit_code 1 "an event that does not come"
expect_output 'demo/9 2026-12-24T10:00:01Z turn_ended task=1' "an event that does not come"
expect_output 'no event /task_closed/ in 1 s' "an event that does not come"
passed "wait-for-event returns the feed and fails after the time"

touch "$stand/claude-profile/signed-in" "$WORKSPACE/daemon-runs"
call stand.sh remove "$stand"
expect_exit_code 1 "remove with a running daemon"
expect_output 'stop the daemon' "remove with a running daemon"
[ -e "$stand/claude-profile/signed-in" ] || fail "remove with a running daemon signed out"
rm "$WORKSPACE/daemon-runs"
passed "remove refuses while the daemon answers"

touch "$WORKSPACE/logout-is-broken"
call stand.sh remove "$stand"
expect_exit_code 1 "remove with a profile that stays signed in"
expect_output 'is not signed out' "remove with a profile that stays signed in"
[ -e "$stand/config/config.toml" ] || fail "remove deleted a stand that is still signed in"
rm "$WORKSPACE/logout-is-broken"
passed "remove keeps the stand until the profile is signed out"

call stand.sh remove "$stand"
expect_exit_code 0 "remove"
[ ! -e "$stand" ] || fail "remove left the stand"
passed "remove signs out and deletes the stand"
