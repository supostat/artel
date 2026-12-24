#!/usr/bin/env bash
set -euo pipefail

adapter_package=@agentclientprotocol/claude-agent-acp
adapter_version=0.119.2
mark_of_the_stand=.artel-stage-acceptance-stand
start_of_the_agent_command='command = ["env", '
closed_network='"HTTPS_PROXY=http://127.0.0.1:9", "HTTP_PROXY=http://127.0.0.1:9", '

show_usage() {
  cat >&2 <<'USAGE'
usage: stand.sh create <directory>
       stand.sh close-network <directory>
       stand.sh open-network <directory>
       stand.sh remove <directory>
USAGE
  exit 2
}

refuse() {
  echo "stand.sh: $1" >&2
  exit 1
}

require_programs() {
  local program
  for program in claude git node npm; do
    command -v "$program" >/dev/null || refuse "$program is not installed"
  done
  for program in artel arteld; do
    [ -x "$repository/target/debug/$program" ] ||
      refuse "$repository/target/debug/$program is not built, run: cargo build --workspace"
  done
}

write_claude_profile() {
  mkdir "$stand/claude-profile"
  cat >"$stand/claude-profile/settings.json" <<'JSON'
{
  "attribution": { "commit": "", "pr": "" },
  "autoMemoryEnabled": false,
  "disableClaudeAiConnectors": true
}
JSON
}

write_demo_repository() {
  mkdir -p "$stand/demo/test"
  cat >"$stand/demo/package.json" <<'JSON'
{ "name": "demo-stream", "private": true, "type": "module", "scripts": { "test": "node --test" } }
JSON
  cat >"$stand/demo/stream.js" <<'JAVASCRIPT'
export class Stream {
  #events = [];

  publish(event) {
    this.#events.push(event);
  }

  readAll() {
    return [...this.#events];
  }
}
JAVASCRIPT
  cat >"$stand/demo/test/stream.test.js" <<'JAVASCRIPT'
import assert from "node:assert/strict";
import test from "node:test";
import { Stream } from "../stream.js";

test("published events are read in order", () => {
  const stream = new Stream();
  stream.publish("first");
  stream.publish("second");
  assert.deepEqual(stream.readAll(), ["first", "second"]);
});
JAVASCRIPT
  git -C "$stand/demo" init --quiet --initial-branch=main
  git -C "$stand/demo" add --all
  git -C "$stand/demo" -c user.name=Demo -c user.email=demo@example.com -c commit.gpgsign=false \
    commit --quiet --message "Start the stream"
}

write_settings() {
  mkdir -p "$stand/config" "$stand/data/workflows" "$stand/data/projects/demo"
  cat >"$stand/config/config.toml" <<TOML
data_dir = "$stand/data"

[agents.claude]
kind = "acp"
$start_of_the_agent_command"CLAUDE_CONFIG_DIR=$stand/claude-profile", "CLAUDE_CODE_EXECUTABLE=$(command -v claude)", "CLAUDE_CODE_DISABLE_AUTO_MEMORY=1", "node", "$stand/adapter/node_modules/$adapter_package/dist/index.js"]
env = ["HOME", "PATH", "USER"]
permission_mode = "default"

[roles]
implement = ["claude"]

[projects.demo]
path = "$stand/demo"
TOML
  cat >"$stand/data/workflows/one.toml" <<'TOML'
name = "one"

[[step]]
id = "implement"
instruction = "Do exactly what the task title says, then signal that the step is ready."
TOML
  echo 'turn_timeout = "10m"' >"$stand/data/projects/demo/config.toml"
}

write_launcher() {
  printf '#!/usr/bin/env bash\nexec %q --config-dir %q "$@"\n' \
    "$repository/target/debug/$1" "$stand/config" >"$stand/$1"
  chmod +x "$stand/$1"
}

install_adapter() {
  mkdir "$stand/adapter"
  npm install --prefix "$stand/adapter" --ignore-scripts --save-exact \
    --no-audit --no-fund --loglevel=error "$adapter_package@$adapter_version" >&2
}

create_stand() {
  repository=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
  require_programs
  mkdir "$1" || refuse "$1 could not be created, name a directory that does not exist yet"
  stand=$(cd "$1" && pwd -P)
  trap 'rm -rf "$stand"' EXIT
  touch "$stand/$mark_of_the_stand"
  write_claude_profile
  write_demo_repository
  write_settings
  write_launcher artel
  write_launcher arteld
  install_adapter
  trap - EXIT
  echo "stand:   $stand"
  printf 'daemon:  %q\n' "$stand/arteld"
  printf 'sign in: CLAUDE_CONFIG_DIR=%q claude auth login\n' "$stand/claude-profile"
}

open_stand() {
  [ -f "$1/$mark_of_the_stand" ] || refuse "$1 is not a stand of the acceptance"
  stand=$(cd "$1" && pwd -P)
}

network_is_closed() {
  grep -qF "$start_of_the_agent_command$closed_network" "$stand/config/config.toml"
}

replace_in_settings() {
  sed "s|$1|$2|" "$stand/config/config.toml" >"$stand/config/config.toml.new"
  mv "$stand/config/config.toml.new" "$stand/config/config.toml"
}

close_network() {
  local agent_command_pattern='^command = \["env", '
  network_is_closed || replace_in_settings "$agent_command_pattern" "&$closed_network"
  network_is_closed || refuse "the agent command in $stand/config/config.toml was not recognized"
}

open_network() {
  replace_in_settings "$closed_network" ""
}

refuse_while_the_daemon_runs() {
  local answer
  answer=$("$stand/artel" project list 2>&1) || true
  grep -qF 'arteld is not running' <<<"$answer" ||
    refuse "stop the daemon of $stand first, artel answered: $answer"
}

sign_out() {
  local status
  CLAUDE_CONFIG_DIR="$stand/claude-profile" claude auth logout || true
  status=$(CLAUDE_CONFIG_DIR="$stand/claude-profile" claude auth status 2>&1) || true
  grep -qE '"loggedIn": *false' <<<"$status" ||
    refuse "$stand is kept, its Claude profile is not signed out: $status"
}

remove_stand() {
  refuse_while_the_daemon_runs
  sign_out
  rm -rf "$stand"
}

[ $# -eq 2 ] || show_usage
case $1 in
  create)
    create_stand "$2"
    ;;
  close-network)
    open_stand "$2"
    close_network
    ;;
  open-network)
    open_stand "$2"
    open_network
    ;;
  remove)
    open_stand "$2"
    remove_stand
    ;;
  *)
    show_usage
    ;;
esac
