#!/usr/bin/env bash
set -euo pipefail

container=artel-stage-acceptance
image=ubuntu:24.04
limits_that_let_a_user_raise_the_priority=(--ulimit nice=40 --ulimit rtprio=99)
seconds_for_processes_to_end=5
surroundings_of_dev=(
  --workdir /src
  --env HOME=/home/dev
  --env USER=dev
  --env PATH=/home/dev/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
  --env CARGO_TARGET_DIR=/home/dev/target
  --env CARGO_PROFILE_DEV_DEBUG=0
  --env CARGO_PROFILE_TEST_DEBUG=0
  --env CARGO_INCREMENTAL=0
)

show_usage() {
  cat >&2 <<'USAGE'
usage: ubuntu.sh up
       ubuntu.sh run <command> [argument...]
       ubuntu.sh run-beside-group-zero <command> [argument...]
       ubuntu.sh repeat <rounds> <command> [argument...]
       ubuntu.sh down
USAGE
  exit 2
}

container_exists() {
  docker container inspect "$container" >/dev/null 2>&1
}

run_as_dev() {
  docker exec --user dev "${surroundings_of_dev[@]}" "$container" "$@"
}

run_as_dev_beside_group_zero() {
  docker exec "${surroundings_of_dev[@]}" "$container" \
    unshare --pid --fork --mount-proc /sbin/docker-init -- \
    setpriv --reuid=dev --regid=dev --init-groups "$@"
}

install_system_packages() {
  docker exec --env DEBIAN_FRONTEND=noninteractive "$container" bash -euc '
    apt-get update -qq >/dev/null
    apt-get install -y -qq ca-certificates curl gcc git libc6-dev procps >/dev/null
    useradd --create-home dev
  '
}

install_rust() {
  run_as_dev bash -euo pipefail -c '
    curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal >/dev/null
  '
}

show_versions() {
  run_as_dev bash -euc '. /etc/os-release; echo "$PRETTY_NAME"; cargo --version'
}

start_container() {
  if container_exists; then
    echo "container $container already exists, remove it with: ubuntu.sh down" >&2
    exit 1
  fi
  local repository
  repository=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
  docker create --init --cap-add SYS_ADMIN "${limits_that_let_a_user_raise_the_priority[@]}" \
    --name "$container" --volume "$repository:/src:ro" "$image" sleep infinity >/dev/null
  if ! { docker start "$container" >/dev/null && install_system_packages && install_rust && show_versions; }; then
    remove_container
    echo "container $container could not be prepared" >&2
    exit 1
  fi
}

processes_of_dev() {
  docker exec "$container" ps -u dev -o pid=,args= || true
}

processes_left_by_the_rounds() {
  local seconds_waited=0
  while [ -n "$(processes_of_dev)" ] && [ "$seconds_waited" -lt "$seconds_for_processes_to_end" ]; do
    sleep 1
    seconds_waited=$((seconds_waited + 1))
  done
  processes_of_dev
}

repeat_command() {
  local rounds=$1
  shift
  local outputs failed_rounds=0 round exit_code left_processes
  outputs=$(mktemp -d)
  trap "rm -rf '$outputs'" EXIT
  for round in $(seq 1 "$rounds"); do
    exit_code=0
    run_as_dev "$@" >"$outputs/$round" 2>&1 || exit_code=$?
    if [ "$exit_code" -ne 0 ]; then
      failed_rounds=$((failed_rounds + 1))
      echo "=== round $round failed with exit code $exit_code"
      cat "$outputs/$round"
    fi
  done
  echo "=== outcomes of $rounds rounds, failed rounds: $failed_rounds"
  cat "$outputs"/* | { grep -E '^test .* \.\.\. ' || true; } | sort | uniq -c
  left_processes=$(processes_left_by_the_rounds)
  if [ -n "$left_processes" ]; then
    echo "=== processes left running"
    echo "$left_processes"
  fi
  [ "$failed_rounds" -eq 0 ] && [ -z "$left_processes" ]
}

remove_container() {
  docker rm --force "$container" >/dev/null
}

[ $# -ge 1 ] || show_usage
subcommand=$1
shift
case $subcommand in
  up)
    [ $# -eq 0 ] || show_usage
    start_container
    ;;
  run)
    [ $# -ge 1 ] || show_usage
    run_as_dev "$@"
    ;;
  run-beside-group-zero)
    [ $# -ge 1 ] || show_usage
    run_as_dev_beside_group_zero "$@"
    ;;
  repeat)
    [ $# -ge 2 ] || show_usage
    [[ $1 =~ ^[1-9][0-9]*$ ]] || show_usage
    repeat_command "$@"
    ;;
  down)
    [ $# -eq 0 ] || show_usage
    remove_container
    ;;
  *)
    show_usage
    ;;
esac
