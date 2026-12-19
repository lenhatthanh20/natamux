#!/usr/bin/env bash
# Usage: scripts/manual-test.test.sh
# Checks scripts/manual-test.sh with a fake gh, ditto, xattr, trash and app. No network, no real
# home, no real gh.
set -u
fails=0
tmp=$(mktemp -d)
# A copy under a path with a space, as a worktree in "Application Support" has.
mkdir -p "$tmp/with space/scripts"
cp "$(dirname "$0")/manual-test.sh" "$(dirname "$0")/fake-agent.sh" "$tmp/with space/scripts/"
script="$tmp/with space/scripts/manual-test.sh"
trap 'kill $(cat "$tmp"/pids 2>/dev/null) 2>/dev/null; rm -rf "$tmp"' EXIT
stubs="$tmp/bin"
mkdir -p "$stubs" "$tmp/home" "$tmp/trash"
export HOME="$tmp/home" FAKE="$tmp/fake" TRASH_DIR="$tmp/trash"
unset NATAMUX_MANUAL_DIR

# The fake gh answers from files in $FAKE: runs (ids, newest first), job-<id> (app-macos
# conclusion), run-<id> (path, head repo and commit), attest-fails.
cat >"$stubs/gh" <<'EOF'
#!/usr/bin/env bash
echo "gh $*" >>"$FAKE/calls.log"
case "$1 $2" in
  "run list") cat "$FAKE/runs" 2>/dev/null ;;
  "run view") cat "$FAKE/job-$3" 2>/dev/null ;;
  "api repos/lenhatthanh20/natamux/actions/runs/"*)
    id="${2##*/}"
    [ -f "$FAKE/run-$id" ] || { echo "Not Found" >&2; exit 1; }
    cat "$FAKE/run-$id"
    ;;
  "run download")
    while [ $# -gt 1 ] && [ "$1" != -D ]; do shift; done
    mkdir -p "$2" && echo zip >"$2/natamux-app-macos-arm64.zip"
    ;;
  "attestation verify") [ ! -f "$FAKE/attest-fails" ] ;;
  *) exit 1 ;;
esac
EOF
cat >"$stubs/ditto" <<'EOF'
#!/usr/bin/env bash
mkdir -p "$4/Natamux.app/Contents/MacOS"
cp "$FAKE/app" "$4/Natamux.app/Contents/MacOS/natamux-app"
EOF
printf '#!/bin/sh\necho "xattr $*" >>"$FAKE/calls.log"\n' >"$stubs/xattr"
printf '#!/bin/sh\necho "trash $*" >>"$FAKE/calls.log"\nmv "$1" "$TRASH_DIR/$(date +%%s%%N)"\n' >"$stubs/trash"
chmod +x "$stubs"/*
export PATH="$stubs:$PATH"

# The fake app writes its flags and environment, then waits as the real app does.
fake_app() {
  mkdir -p "$FAKE"
  cat >"$FAKE/app" <<'EOF'
#!/usr/bin/env bash
dir="$(cd "$(dirname "$0")/../../../.." && pwd)"
echo "$*" >"$dir/flags"
env >"$dir/env"
exec -a "$0" sleep 300
EOF
  chmod +x "$FAKE/app"
}

reset() {
  rm -rf "$FAKE" "$tmp/box" "$tmp/out" "$tmp/err"
  fake_app
  export NATAMUX_MANUAL_DIR="$tmp/box"
}

# run <args...>: the script's exit code in $code, output in $tmp/out and $tmp/err.
run() {
  bash "$script" "$@" >"$tmp/out" 2>"$tmp/err"
  code=$?
}

check() {
  if eval "$2"; then echo "ok   $1"; else
    echo "FAIL $1"
    sed 's/^/     /' "$tmp/out" "$tmp/err" 2>/dev/null
    fails=$((fails + 1))
  fi
}

green_run() { # green_run <id> <sha>
  echo success >"$FAKE/job-$1"
  echo ".github/workflows/rust.yml lenhatthanh20/natamux $2" >"$FAKE/run-$1"
}

# fetch <branch>
reset
printf '30\n20\n10\n' >"$FAKE/runs"
echo failure >"$FAKE/job-30"
echo skipped >"$FAKE/job-20"
green_run 10 abc123
run fetch feat/x
check "fetch: exit 0" '[ "$code" = 0 ]'
check "fetch: newest run with a passed app-macos job" 'grep -q "Run 10, commit abc123" "$tmp/out"'
check "fetch: app in the sandbox" '[ -x "$tmp/box/app/Natamux.app/Contents/MacOS/natamux-app" ]'
check "fetch: only the app artifact" '[ "$(grep -c "run download" "$FAKE/calls.log")" = 1 ] && grep -q "run download 10 -R lenhatthanh20/natamux -n natamux-app-macos-arm64 " "$FAKE/calls.log"'
check "fetch: attestation checked" 'grep -q "attestation verify .*natamux-app-macos-arm64.zip -R lenhatthanh20/natamux" "$FAKE/calls.log"'
check "fetch: quarantine removed from the app only" 'grep -q "xattr -dr com.apple.quarantine $tmp/box/download/app/Natamux.app" "$FAKE/calls.log"'
check "fetch: no download folder left" '[ ! -e "$tmp/box/download" ]'

green_run 30 def456
run fetch feat/x
check "fetch again: the old app is replaced whole" '[ "$code" = 0 ] && grep -q "Run 30" "$tmp/out" && [ -x "$tmp/box/app/Natamux.app/Contents/MacOS/natamux-app" ] && [ ! -e "$tmp/box/app/app" ]'

reset
printf '30\n' >"$FAKE/runs"
echo failure >"$FAKE/job-30"
run fetch feat/x
check "fetch: no green run names the branch" '[ "$code" != 0 ] && grep -q "branch feat/x" "$tmp/err"'

reset
printf '10\n' >"$FAKE/runs"
green_run 10 abc123
touch "$FAKE/attest-fails"
run fetch feat/x
check "fetch: failed attestation stops, no app" '[ "$code" != 0 ] && grep -q "attestation" "$tmp/err" && [ ! -e "$tmp/box/app" ]'

run fetch
check "fetch: no branch is a usage error" '[ "$code" = 2 ] && grep -q "Usage" "$tmp/err"'

# fetch --run <id>
reset
green_run 77 fff000
run fetch --run 77
check "fetch --run: rust.yml of the repo is used" '[ "$code" = 0 ] && grep -q "Run 77, commit fff000" "$tmp/out"'
reset
echo success >"$FAKE/job-77"
echo ".github/workflows/site.yml lenhatthanh20/natamux aaa" >"$FAKE/run-77"
run fetch --run 77
check "fetch --run: another workflow is refused" '[ "$code" != 0 ] && grep -q "not a rust.yml run" "$tmp/err" && ! grep -q "run download" "$FAKE/calls.log"'
echo ".github/workflows/rust.yml someone/natamux aaa" >"$FAKE/run-77"
run fetch --run 77
check "fetch --run: a fork's run is refused" '[ "$code" != 0 ] && grep -q "someone/natamux" "$tmp/err"'
run fetch --run 99
check "fetch --run: an unknown run" '[ "$code" != 0 ] && grep -q "Run 99 was not found" "$tmp/err"'
run fetch --run
check "fetch --run: no id" '[ "$code" = 2 ]'
run fetch --run abc
check "fetch --run: not a number" '[ "$code" = 2 ]'

# repo
reset
run repo
check "repo: one commit and a .natamux.json" '[ "$(git -C "$tmp/box/repo" rev-list --count HEAD)" = 1 ] && [ -f "$tmp/box/repo/.natamux.json" ]'
run repo
check "repo: twice keeps one commit" '[ "$code" = 0 ] && [ "$(git -C "$tmp/box/repo" rev-list --count HEAD)" = 1 ]'

# start, stop
reset
run start
check "start: before fetch says the app is missing" '[ "$code" != 0 ] && grep -q "No app" "$tmp/err" && [ ! -s "$tmp/box/app.pid" ]'
green_run 10 abc
run fetch --run 10
run start --theme blue
check "start: a bad theme is refused" '[ "$code" != 0 ] && grep -q "light or dark" "$tmp/err" && [ ! -e "$tmp/box/app.pid" ]'
run start --size big
check "start: a bad size is refused" '[ "$code" != 0 ] && grep -q "WxH" "$tmp/err"'
CLAUDECODE=1 CLAUDE_CODE_ENTRYPOINT=cli NATAMUX_TOKEN=t NATAMUX_URL=http://x NATAMUX_PORT=1 NATAMUX_TASK_ID=T-1 \
  run start --fake-daemon --size 1200x800 --theme dark
pid=$(cat "$tmp/box/app.pid" 2>/dev/null)
echo "$pid" >>"$tmp/pids"
for _ in $(seq 1 50); do [ -s "$tmp/box/env" ] && break; sleep 0.1; done
check "start: pid and log files" '[ "$code" = 0 ] && kill -0 "$pid" && [ -f "$tmp/box/app.log" ]'
check "start: flags reach the app" 'grep -qx -- "--fake-daemon --size 1200x800 --theme dark" "$tmp/box/flags"'
check "start: no CLAUDE or caller NATAMUX values" '! grep -qE "^(CLAUDE|NATAMUX_(TOKEN|URL|PORT|TASK_ID)=)" "$tmp/box/env"'
check "start: sandbox app folder and repo" 'grep -qx "NATAMUX_APP_DIR=$tmp/box/natamux" "$tmp/box/env" && grep -qx "NATAMUX_REPO_DIR=$tmp/box/repo" "$tmp/box/env"'
check "start: fake agent by default" 'grep -q "^NATAMUX_CLAUDE_COMMAND=.*/scripts/fake-agent.sh$" "$tmp/box/env"'
check "start: the fake agent command runs from a path with spaces" 'command=$(sed -n "s/^NATAMUX_CLAUDE_COMMAND=//p" "$tmp/box/env") && [ "$(bash -c "$command -p" <<<"Task: T" 2>/dev/null)" = "Add fixed message" ]'
check "start: HOME stays the real one" 'grep -qx "HOME=$HOME" "$tmp/box/env"'
run start
check "start: refused while the sandbox app runs" '[ "$code" != 0 ] && grep -q "already runs" "$tmp/err"'
# The wait below must see the new app's flags, not the old file, or stop races its start.
rm -f "$tmp/box/flags"
run restart
newpid=$(cat "$tmp/box/app.pid")
echo "$newpid" >>"$tmp/pids"
for _ in $(seq 1 50); do grep -q -- --theme "$tmp/box/flags" 2>/dev/null && break; sleep 0.1; done
check "restart: a new pid with the same flags" '[ "$newpid" != "$pid" ] && kill -0 "$newpid" && ! kill -0 "$pid" 2>/dev/null && grep -qx -- "--fake-daemon --size 1200x800 --theme dark" "$tmp/box/flags"'
run stop
check "stop: ends the sandbox app" '[ "$code" = 0 ] && ! kill -0 "$newpid" 2>/dev/null'
run stop
check "stop: twice is harmless" '[ "$code" = 0 ] && grep -q "No sandbox app" "$tmp/out"'
sleep 300 &
other=$!
echo "$other" >>"$tmp/pids"
echo "$other" >"$tmp/box/app.pid"
run stop
check "stop: never ends a process that is not the sandbox app" '[ "$code" = 0 ] && kill -0 "$other"'
kill "$other"; wait "$other" 2>/dev/null

rm -f "$tmp/box/flags" "$tmp/box/env"
run start --agent real
pid=$(cat "$tmp/box/app.pid")
echo "$pid" >>"$tmp/pids"
for _ in $(seq 1 50); do [ -s "$tmp/box/env" ] && break; sleep 0.1; done
check "start --agent real: no fake agent" '! grep -q "^NATAMUX_CLAUDE_COMMAND=" "$tmp/box/env"'

# clean
run clean
check "clean: stops, then the sandbox goes to the Trash" '[ "$code" = 0 ] && ! kill -0 "$pid" 2>/dev/null && [ ! -e "$tmp/box" ] && grep -q "trash $tmp/box$" "$FAKE/calls.log"'
run clean
check "clean: no sandbox is harmless" '[ "$code" = 0 ] && grep -q "No sandbox" "$tmp/out"'
reset
mkdir -p "$tmp/box"
# macOS has /usr/bin/trash, so the PATH gets only the tools the script needs.
mkdir "$tmp/notrash"
for tool in bash git dirname basename tr sed cat ps mkdir; do ln -s "$(command -v "$tool")" "$tmp/notrash/$tool"; done
PATH="$tmp/notrash" run clean
check "clean: without trash the sandbox stays" '[ "$code" != 0 ] && grep -q "trash is not on the PATH" "$tmp/err" && [ -d "$tmp/box" ]'

# stop waits for a daemon that takes its time to end (T-0486 bug 3).
reset
green_run 10 abc
run fetch --run 10
macos="$tmp/box/app/Natamux.app/Contents/MacOS"
printf '#!/usr/bin/env bash\ntrap "" TERM\nexec -a "$0" sleep 2\n' >"$macos/natamux-daemon"
printf '#!/usr/bin/env bash\n"$(dirname "$0")/natamux-daemon" &\nexec -a "$0" sleep 300\n' >"$macos/natamux-app"
chmod +x "$macos/natamux-daemon" "$macos/natamux-app"
run start
echo "$(cat "$tmp/box/app.pid")" >>"$tmp/pids"
sleep 0.5
daemon=$(pgrep -P "$(cat "$tmp/box/app.pid")")
run stop
check "stop: waits until the daemon has ended" '[ "$code" = 0 ] && [ -n "$daemon" ] && ! kill -0 "$daemon" 2>/dev/null'

# Sandbox rules
reset
NATAMUX_MANUAL_DIR="$HOME/Library/Application Support/Natamux" run repo
check "sandbox: the real app folder is refused" '[ "$code" != 0 ] && grep -q "real Natamux folder" "$tmp/err"'
NATAMUX_MANUAL_DIR="$HOME/Library/Application Support/Natamux/x" run repo
check "sandbox: inside the real app folder is refused" '[ "$code" != 0 ]'
mkdir -p "$HOME/Library/Application Support"
ln -s "$HOME/Library/Application Support" "$tmp/support"
NATAMUX_MANUAL_DIR="$tmp/support" run repo
check "sandbox: a symlink to the real folder, other case, is refused" '[ "$code" != 0 ] && grep -q "real Natamux folder" "$tmp/err"'
NATAMUX_MANUAL_DIR="box" run repo
check "sandbox: a relative path is refused" '[ "$code" != 0 ] && grep -q "absolute" "$tmp/err"'
NATAMUX_MANUAL_DIR="$tmp/sand box" run repo
check "sandbox: spaces work" '[ "$code" = 0 ] && [ -d "$tmp/sand box/repo/.git" ]'
NATAMUX_MANUAL_DIR="" TMPDIR="$tmp/t/" run repo
check "sandbox: empty uses TMPDIR and the branch slug" '[ "$code" = 0 ] && ls -d "$tmp"/t/natamux-manual/*/repo >/dev/null 2>&1 && ! ls "$tmp/t/natamux-manual" | grep -q /'

run
check "no command: usage" '[ "$code" = 2 ]'
run launch
check "unknown command: usage" '[ "$code" = 2 ]'
check "the script never uses rm" '! grep -qE "(^|[;&|[:space:]])rm " "$script"'

if [ "$fails" -gt 0 ]; then
  echo "$fails failed"
  exit 1
fi
echo "all passed"
