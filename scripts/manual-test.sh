#!/usr/bin/env bash
# Usage: scripts/manual-test.sh <command> [args]
#   fetch <branch> | fetch --run <id>   get the CI build of the app (app-macos) into the sandbox
#   repo                                make a throwaway git repository for the tests
#   start [--agent fake|real] [--fake-daemon] [--size WxH] [--theme light|dark]
#   restart                             stop, then start with the same flags
#   stop                                end the sandbox app and its daemon only
#   clean                               stop, then move the sandbox to the Trash
# The sandbox is $NATAMUX_MANUAL_DIR, else $TMPDIR/natamux-manual/<branch of this checkout>.
# Nothing is built here: the app comes from CI (docs/manual-testing.md).
set -euo pipefail

REPO=lenhatthanh20/natamux
ARTIFACT=natamux-app-macos-arm64
root="$(cd "$(dirname "$0")/.." && pwd)"

usage() {
  sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
}

die() {
  echo "manual-test: $*" >&2
  exit 1
}

# physical <path>: the absolute path with the symlinks of its existing part resolved.
physical() {
  local path="$1" rest=""
  while [ ! -d "$path" ]; do
    rest="/$(basename "$path")$rest"
    path="$(dirname "$path")"
  done
  printf '%s%s\n' "$(cd -P "$path" && pwd)" "$rest"
}

lower() {
  printf '%s' "$1" | tr 'A-Z' 'a-z'
}

slug() {
  lower "$1" | tr -c 'a-z0-9._-' '-'
}

sandbox_dir() {
  local dir="${NATAMUX_MANUAL_DIR:-}" branch
  if [ -z "$dir" ]; then
    branch="$(git -C "$root" rev-parse --abbrev-ref HEAD 2>/dev/null || echo unknown)"
    dir="${TMPDIR:-/tmp}"
    dir="${dir%/}/natamux-manual/$(slug "$branch")"
  fi
  case "$dir" in
    /*) ;;
    *) die "NATAMUX_MANUAL_DIR must be an absolute path: $dir" ;;
  esac
  local real app
  real="$(physical "${HOME:?HOME is not set}/Library/Application Support/Natamux")"
  app="$(physical "$dir/natamux")"
  # macOS folders ignore case, so compare in lower case.
  case "$(lower "$app")/" in
    "$(lower "$real")/"*) die "The sandbox $dir would use the real Natamux folder. Pick another NATAMUX_MANUAL_DIR." ;;
  esac
  printf '%s\n' "${dir%/}"
}

sandbox="$(sandbox_dir)"
app_bin="$sandbox/app/Natamux.app/Contents/MacOS/natamux-app"

need_trash() {
  command -v trash >/dev/null || die "trash is not on the PATH (brew install trash). Nothing was removed."
}

# check_run <id>: the run must be rust.yml of $REPO itself, not of a fork. Prints its head commit.
check_run() {
  local found
  found="$(gh api "repos/$REPO/actions/runs/$1" --jq '.path + " " + .head_repository.full_name + " " + .head_sha')" ||
    die "Run $1 was not found in $REPO."
  case "$found" in
    ".github/workflows/rust.yml $REPO "*) printf '%s\n' "${found##* }" ;;
    *) die "Run $1 is not a rust.yml run of $REPO ($found). Not using its build." ;;
  esac
}

app_job_passed() {
  [ "$(gh run view "$1" -R "$REPO" --json jobs --jq '.jobs[] | select(.name == "app-macos") | .conclusion')" = success ]
}

# find_run <branch>: the newest rust.yml run of the branch whose app-macos job passed.
find_run() {
  local id
  for id in $(gh run list -R "$REPO" --workflow rust.yml --branch "$1" --limit 20 --json databaseId --jq '.[].databaseId'); do
    if app_job_passed "$id"; then
      printf '%s\n' "$id"
      return
    fi
  done
  die "No rust.yml run of branch $1 has a passed app-macos job. Add the PR label \"manual test\" and push."
}

fetch() {
  local run commit download zip
  case "${1:-}" in
    --run)
      [[ "${2:-}" =~ ^[0-9]+$ ]] || usage
      run="$2"
      ;;
    "" | -*) usage ;;
    *) run="$(find_run "$1")" ;;
  esac
  commit="$(check_run "$run")"
  app_job_passed "$run" || die "The app-macos job of run $run did not pass."
  need_trash
  mkdir -p "$sandbox"
  download="$sandbox/download"
  [ ! -e "$download" ] || trash "$download"
  # Only the app zip: no other artifact, no crate sources on this Mac.
  gh run download "$run" -R "$REPO" -n "$ARTIFACT" -D "$download"
  zip="$download/$ARTIFACT.zip"
  [ -f "$zip" ] || die "Run $run has no $ARTIFACT.zip."
  gh attestation verify "$zip" -R "$REPO" >/dev/null ||
    die "The attestation check of run $run failed. The build is not used."
  ditto -x -k "$zip" "$download/app"
  [ -d "$download/app/Natamux.app" ] || die "The zip of run $run has no Natamux.app."
  xattr -dr com.apple.quarantine "$download/app/Natamux.app" 2>/dev/null || true
  # The new app replaces the old one whole, never a mix of both.
  [ ! -e "$sandbox/app" ] || trash "$sandbox/app"
  mv "$download/app" "$sandbox/app"
  trash "$download"
  echo "Run $run, commit $commit"
  echo "App: $sandbox/app/Natamux.app"
}

make_repo() {
  local repo="$sandbox/repo"
  if [ -d "$repo/.git" ]; then
    echo "Repository already there: $repo"
    return
  fi
  mkdir -p "$repo"
  git -C "$repo" init -q
  printf '# Manual test repository\n\nA throwaway repository for Natamux manual tests.\n' >"$repo/README.md"
  printf '{\n  "agents": { "permissionMode": "auto" }\n}\n' >"$repo/.natamux.json"
  git -C "$repo" add README.md .natamux.json
  git -C "$repo" -c user.name=natamux-manual -c user.email=manual@natamux.invalid \
    commit -q -m "Start the manual test repository"
  echo "Repository: $repo"
}

# running: the pid in app.pid when it is the sandbox app, else nothing.
running() {
  local pid
  pid="$(cat "$sandbox/app.pid" 2>/dev/null || true)"
  [[ "$pid" =~ ^[0-9]+$ ]] || return 0
  case "$(ps -p "$pid" -o command= 2>/dev/null || true)" in
    "$app_bin"*) printf '%s\n' "$pid" ;;
  esac
}

start() {
  local agent=fake args=() saved=("$@")
  while [ $# -gt 0 ]; do
    case "$1" in
      --agent)
        [[ "${2:-}" =~ ^(fake|real)$ ]] || die "--agent takes fake or real."
        agent="$2"
        shift 2
        ;;
      --fake-daemon)
        args+=(--fake-daemon)
        shift
        ;;
      --size)
        [[ "${2:-}" =~ ^[0-9]+x[0-9]+$ ]] || die "--size takes WxH, such as 1280x800."
        args+=(--size "$2")
        shift 2
        ;;
      --theme)
        [[ "${2:-}" =~ ^(light|dark)$ ]] || die "--theme takes light or dark."
        args+=(--theme "$2")
        shift 2
        ;;
      *) die "Unknown start flag: $1" ;;
    esac
  done
  [ -x "$app_bin" ] || die "No app in $sandbox/app. Run: scripts/manual-test.sh fetch <branch>"
  [ -z "$(running)" ] || die "The sandbox app already runs (pid $(running)). Run stop first."
  [ -d "$sandbox/repo/.git" ] || make_repo
  # The calling task terminal's own values must not reach the test app: it would talk to the
  # owner's daemon, and Claude Code would lose its transcripts.
  local unset=() name
  for name in $(compgen -e); do
    case "$name" in
      CLAUDE* | NATAMUX_*) unset+=(-u "$name") ;;
    esac
  done
  local set=("NATAMUX_APP_DIR=$sandbox/natamux" "NATAMUX_REPO_DIR=$sandbox/repo")
  # The daemon puts this value into a shell line as it is, so a path with spaces needs quotes.
  [ "$agent" = real ] || set+=("NATAMUX_CLAUDE_COMMAND=$(printf '%q' "$root/scripts/fake-agent.sh")")
  mkdir -p "$sandbox/natamux"
  printf '%s\n' "${saved[@]+"${saved[@]}"}" >"$sandbox/start.args"
  nohup env "${unset[@]+"${unset[@]}"}" "${set[@]}" "$app_bin" "${args[@]+"${args[@]}"}" \
    >"$sandbox/app.log" 2>&1 </dev/null &
  echo "$!" >"$sandbox/app.pid"
  echo "Started pid $! (agent $agent). Log: $sandbox/app.log"
}

stop() {
  local pid children=() child _
  pid="$(running)"
  if [ -z "$pid" ]; then
    [ ! -f "$sandbox/app.pid" ] || : >"$sandbox/app.pid"
    echo "No sandbox app is running."
    return
  fi
  for child in $(pgrep -P "$pid" 2>/dev/null || true); do
    case "$(ps -p "$child" -o command= 2>/dev/null || true)" in
      "$sandbox/app/Natamux.app/Contents/MacOS/"*) children+=("$child") ;;
    esac
  done
  kill "$pid" 2>/dev/null || true
  for _ in $(seq 1 20); do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.5
  done
  # The daemon ends with its app; this is for one that outlived it.
  for child in "${children[@]+"${children[@]}"}"; do
    case "$(ps -p "$child" -o command= 2>/dev/null || true)" in
      "$sandbox/app/Natamux.app/Contents/MacOS/"*) kill "$child" 2>/dev/null || true ;;
    esac
  done
  # A daemon ends its shells before it exits. A start before that finds it still answering.
  for child in "${children[@]+"${children[@]}"}"; do
    for _ in $(seq 1 60); do
      kill -0 "$child" 2>/dev/null || break
      sleep 0.5
    done
  done
  : >"$sandbox/app.pid"
  echo "Stopped pid $pid."
}

restart() {
  local saved=()
  if [ -f "$sandbox/start.args" ]; then
    while IFS= read -r line; do
      [ -z "$line" ] || saved+=("$line")
    done <"$sandbox/start.args"
  fi
  stop
  start "${saved[@]+"${saved[@]}"}"
}

clean() {
  if [ ! -e "$sandbox" ]; then
    echo "No sandbox at $sandbox."
    return
  fi
  need_trash
  stop
  trash "$sandbox"
  echo "Moved $sandbox to the Trash."
}

command="${1:-}"
[ $# -eq 0 ] || shift
case "$command" in
  fetch) fetch "$@" ;;
  repo) make_repo ;;
  start) start "$@" ;;
  restart) restart ;;
  stop) stop ;;
  clean) clean ;;
  *) usage ;;
esac
