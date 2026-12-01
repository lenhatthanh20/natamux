#!/usr/bin/env bash
# Usage: scripts/e2e.test.sh
# Checks how scripts/e2e.sh picks the run whose image E2E_RUN loads, and what it builds, with
# stubs for gh and docker.
set -u
fails=0
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
stubs="$tmp/bin"
mkdir "$stubs"
log="$tmp/calls"

# Run 2 is another workflow, 3 a fork, 4 has no artifact, 5 does not load,
# and 6 is a Rust production-image run.
cat >"$stubs/gh" <<'STUB'
#!/usr/bin/env bash
echo "gh $*" >>"$CALLS"
case "$1 $2" in
'api repos/lenhatthanh20/natamux/actions/runs/4' | \
  'api repos/lenhatthanh20/natamux/actions/runs/5')
  echo '.github/workflows/rust.yml lenhatthanh20/natamux' ;;
'api repos/lenhatthanh20/natamux/actions/runs/2') echo '.github/workflows/ci.yml lenhatthanh20/natamux' ;;
'api repos/lenhatthanh20/natamux/actions/runs/3') echo '.github/workflows/rust.yml someone/natamux' ;;
'api repos/lenhatthanh20/natamux/actions/runs/6') echo '.github/workflows/rust.yml lenhatthanh20/natamux' ;;
'run download')
  [ "$3" = 5 ] || [ "$3" = 6 ] || exit 1
  touch "${@: -1}/images.tar.zst" ;;
*) exit 1 ;;
esac
STUB
cat >"$stubs/docker" <<'STUB'
#!/usr/bin/env bash
echo "docker $*${NATAMUX_DAEMON_TARGET:+ target=$NATAMUX_DAEMON_TARGET}" >>"$CALLS"
! grep -q '^gh run download 5 ' "$CALLS"
STUB
chmod +x "$stubs/gh" "$stubs/docker"

# load <run>: load_run in a subshell; prints its exit code.
load() {
  : >"$log"
  (
    # shellcheck source=scripts/e2e.sh
    source "$(dirname "$0")/e2e.sh"
    load_run "$1"
  ) >/dev/null 2>"$tmp/err"
  echo $?
}

check() {
  if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fails=$((fails + 1)); fi
}

export PATH="$stubs:$PATH" CALLS="$log"

code=$(load 2)
check "refuses a run of another workflow" '[ "$code" = 1 ] && grep -q "not an E2E run" "$tmp/err"'
check "downloads nothing for it" '! grep -q "run download" "$log"'

code=$(load 6)
check "loads the Rust production images from a Rust CI run" \
  '[ "$code" = 0 ] && grep -q "^gh run download 6 --repo lenhatthanh20/natamux -n rust-production-images -D " "$log"'
loaded=$(sed -n 's/^docker load -i //p' "$log")
check "removes the downloaded file after the load" '[ ! -e "$loaded" ]'

code=$(load 3)
check "refuses a run from a fork" '[ "$code" = 1 ] && ! grep -q "run download" "$log"'

code=$(load 4)
check "says when the artifact is gone" \
  '[ "$code" = 1 ] && grep -q "no images artifact" "$tmp/err" && ! grep -q "^docker" "$log"'

code=$(load 5)
loaded=$(sed -n 's/^docker load -i //p' "$log")
check "removes the downloaded file when the load fails" \
  '[ "$code" = 1 ] && grep -q "could not load" "$tmp/err" && [ -n "$loaded" ] && [ ! -e "$loaded" ]'

# compose(): the docker command line uses only the production and E2E files.
compose_line() {
  : >"$log"
  (
    # shellcheck source=scripts/e2e.sh
    source "$(dirname "$0")/e2e.sh"
    compose ps
  ) >/dev/null 2>&1
  cat "$log"
}

check "uses the production and E2E compose files" \
  '[ "$(compose_line)" = "docker compose -p natamux-e2e -f compose.prod.yaml -f compose.e2e.yaml ps" ]'

# build(): only the daemon image, and only in CI or a codespace.
build_line() {
  : >"$log"
  (
    # shellcheck source=scripts/e2e.sh
    source "$(dirname "$0")/e2e.sh"
    build
  ) >/dev/null 2>"$tmp/err"
  echo $?
}

code=$(CI=1 build_line)
check "builds only the daemon image" \
  '[ "$code" = 0 ] && [ "$(cat "$log")" = "docker compose -p natamux-e2e -f compose.prod.yaml -f compose.e2e.yaml build daemon" ]'

# E2E_PREBUILT=1: the binaries of target/release, in a folder of their own for the test.
prebuilt_line() {
  : >"$log"
  (
    # shellcheck source=scripts/e2e.sh
    source "$(cd "$(dirname "$0")" && pwd)/e2e.sh"
    cd "$1" || exit 2
    build
  ) >/dev/null 2>"$tmp/err"
  echo $?
}
mkdir -p "$tmp/work/target/release"
code=$(CI=1 E2E_PREBUILT=1 prebuilt_line "$tmp/work")
check "refuses a prebuilt image without the binaries" \
  '[ "$code" = 1 ] && grep -q "needs target/release/natamux-daemon" "$tmp/err" && [ ! -s "$log" ]'
for name in natamux-daemon natamux nmx; do
  touch "$tmp/work/target/release/$name"
  chmod +x "$tmp/work/target/release/$name"
done
code=$(CI=1 E2E_PREBUILT=1 prebuilt_line "$tmp/work")
check "builds the image from the prebuilt binaries" \
  '[ "$code" = 0 ] && [ "$(cat "$log")" = "docker compose -p natamux-e2e -f compose.prod.yaml -f compose.e2e.yaml build daemon target=daemon-prebuilt" ]'

code=$(CI= CODESPACES= build_line)
check "refuses to build outside CI and codespaces" '[ "$code" = 1 ] && [ ! -s "$log" ]'

if [ "$fails" -gt 0 ]; then
  echo "$fails failed"
  exit 1
fi
echo "all passed"
