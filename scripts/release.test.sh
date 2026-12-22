#!/usr/bin/env bash
# Usage: scripts/release.test.sh [--published]
# Checks that the files of the next release agree with each other. The version comes from
# crates/natamux-app/Cargo.toml. The Release workflow checks only the crates and the notes file,
# and only after the tag is pushed; this finds the same mistakes, and more, on the pull request.
# With --published, it checks the pushed tag, the Release run and the GitHub release instead,
# with its signature. That needs gh, signed in, minisign, and the network.
set -u
cd "$(dirname "$0")/.."
fails=0

check() {
  if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fails=$((fails + 1)); fi
}

skip() {
  echo "skip $1"
}

finish() {
  [ "$fails" = 0 ] && echo "all release checks passed" || echo "$fails release checks failed"
  exit "$fails"
}

rust_version_of() {
  sed -n 's/^version = "\(.*\)"$/\1/p' "$1" | head -n 1
}

bundle_version() {
  sed -n '/<key>CFBundleShortVersionString<\/key>/{n;s/.*<string>\(.*\)<\/string>.*/\1/p;}' \
    crates/natamux-app/resources/Info.plist
}

version=$(rust_version_of crates/natamux-app/Cargo.toml)
tag="v$version"
notes="docs/releases/$tag.md"
changelog="site/src/content/docs/docs/help/changelog.md"
homepage="site/src/pages/index.astro"
download_page="site/src/pages/download.astro"
prev=$(ls docs/releases | sed 's/\.md$//' | sort -V | grep -vx "$tag" | tail -n 1)
# The files .github/workflows/release.yml publishes, besides SHA256SUMS.txt.
files="Natamux-mac-arm64.dmg Natamux-mac-x64.dmg Natamux-win-x64.exe Natamux-linux-x86_64.AppImage
  Natamux-linux-amd64.deb Natamux-linux-x64.tar.gz"

if [ "${1:-}" = "--published" ]; then
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT

  # An annotated tag lists its own object first and then the commit, as <tag>^{}.
  sha=$(git ls-remote --tags origin "refs/tags/$tag" "refs/tags/$tag^{}" | sort -k 2 | tail -n 1 | cut -f 1)
  check "tag $tag is on origin" '[ -n "$sha" ]'
  [ -n "$sha" ] || finish
  check "tag $tag is annotated" '[ -n "$(git ls-remote --tags origin "refs/tags/$tag^{}")" ]'
  check "tag $tag is on main" \
    '[[ "$(gh api "repos/{owner}/{repo}/compare/$sha...main" --jq .status)" =~ ^(ahead|identical)$ ]]'
  check "tag $tag has version $version" \
    '[ "$(gh api "repos/{owner}/{repo}/contents/crates/natamux-app/Cargo.toml?ref=$sha" --jq .content \
      | base64 -d | sed -n "s/^version = \"\(.*\)\"$/\1/p" | head -n 1)" = "$version" ]'

  check "the Release run of $tag succeeded" \
    '[ "$(gh run list --workflow release.yml --branch "$tag" --event push --json conclusion --jq ".[0].conclusion")" = success ]'

  gh release view "$tag" --json name,isDraft,isPrerelease,body,assets >"$tmp/release.json" 2>/dev/null
  check "release $tag exists" '[ -s "$tmp/release.json" ]'
  [ -s "$tmp/release.json" ] || finish
  field() { gh release view "$tag" --json name,isDraft,isPrerelease,body,assets --jq "$1"; }
  check "release is named Natamux $tag" '[ "$(field .name)" = "Natamux $tag" ]'
  check "release is not a draft" '[ "$(field .isDraft)" = false ]'
  check "release is not a prerelease" '[ "$(field .isPrerelease)" = false ]'
  check "release body is $notes" \
    '[ "$(field .body | tr -d "\r" | sed -e "s/[[:space:]]*$//")" = "$(sed -e "s/[[:space:]]*$//" "$notes")" ]'
  for file in $files SHA256SUMS.txt SHA256SUMS.txt.minisig; do
    check "release has $file" 'field ".assets[].name" | grep -qx "$file"'
  done
  # The app installs no update without this signature.
  signer=$(sed -n 's/^pub const RELEASE_SIGNER: &str = "\(.*\)";$/\1/p' crates/natamux-update/src/signature.rs)
  if command -v minisign >/dev/null; then
    check "SHA256SUMS.txt is signed by RELEASE_SIGNER for natamux $tag" \
      'gh release download "$tag" --dir "$tmp/signed" --pattern "SHA256SUMS.txt*" \
        && [ "$(minisign -V -Q -m "$tmp/signed/SHA256SUMS.txt" -P "$signer")" = "natamux $tag" ]'
    # The app takes only the legacy form, "Ed" (base64 "RW").
    check "SHA256SUMS.txt.minisig is in the legacy form (minisign -S -l)" \
      '[ "$(sed -n 2p "$tmp/signed/SHA256SUMS.txt.minisig" | cut -c 1-2)" = RW ]'
  else
    check "SHA256SUMS.txt is signed (install minisign to check it: brew install minisign)" false
  fi
  check "release is the latest" '[ "$(gh release view --json tagName --jq .tagName)" = "$tag" ]'
  check "SHA256SUMS.txt matches the .dmg" \
    'gh release download "$tag" --dir "$tmp" --pattern SHA256SUMS.txt --pattern Natamux-mac-arm64.dmg \
      && (cd "$tmp" && grep " Natamux-mac-arm64.dmg$" SHA256SUMS.txt | shasum -a 256 -c - >/dev/null)'
  finish
fi

# Prints the section of a release in the changelog: from its heading to the next release heading.
changelog_from() {
  awk -v h="## $1 " 'index($0, h) == 1 { on = 1; print; next } /^## v/ { on = 0 } on' "${2:-$changelog}"
}
section=$(changelog_from "$tag")

# link_ok <link>: a /docs/ link of the site points to a page, and to a heading of it.
link_ok() {
  local path=${1%%#*} anchor="" page
  [[ $1 == *#* ]] && anchor=${1#*#}
  path=${path#/docs/}
  path=${path%/}
  page="site/src/content/docs/docs/$path.md"
  [ -f "$page" ] || page="site/src/content/docs/docs/$path.mdx"
  [ -f "$page" ] || page="site/src/content/docs/docs/${path:+$path/}index.md"
  [ -f "$page" ] || return 1
  [ -z "$anchor" ] && return 0
  sed -n 's/^#\{2,6\} //p' "$page" | tr '[:upper:]' '[:lower:]' | sed -e 's/[^a-z0-9 -]//g' -e 's/ /-/g' \
    | grep -qx "$anchor"
}

# Prints the /docs/ links in the given text. Links to the site use its full address in the notes.
# Notes before natamux.dev use the old host, which still redirects.
links_in() {
  grep -oE '\]\((https://natamux\.(dev|github\.io))?/docs/[^)]*\)' | sed -E 's#^\]\((https://natamux\.(dev|github\.io))?##; s#\)$##'
}

# Notes with the old site host as natamux.dev, so notes from before and after the move compare equal.
dev_host() {
  sed 's#https://natamux\.github\.io/#https://natamux.dev/#g' "$1"
}

# Case 1: the version in the Rust crates.
check "version $version looks like X.Y.Z" '[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]]'
for manifest in crates/*/Cargo.toml; do
  check "$manifest is $version" '[ "$(rust_version_of "$manifest")" = "$version" ]'
done
# Claude Code updates an installed plugin only when its version changes.
check "the Claude Code plugin is $version" \
  'grep -qF "\"version\": \"$version\"" plugins/natamux/.claude-plugin/plugin.json'
check "the macOS bundle is $version" '[ "$(bundle_version)" = "$version" ]'
# Without these keys macOS denies a program in a Natamux terminal with no prompt. Same set as Ghostty.
usage_keys="AppleEvents BluetoothAlways Calendars Camera Contacts LocalNetwork Location Microphone Motion
  PhotoLibrary Reminders SpeechRecognition SystemAdministration"
for name in $usage_keys; do
  check "the macOS bundle has NS${name}UsageDescription" \
    'sed -n "/<key>NS${name}UsageDescription<\/key>/{n;p;}" crates/natamux-app/resources/Info.plist \
      | grep -qE "<string>[^<]+</string>"'
done
check "the macOS bundle has 13 usage descriptions" \
  '[ "$(grep -c "UsageDescription</key>" crates/natamux-app/resources/Info.plist)" = 13 ]'
check "the web packages are gone" '[ ! -e packages ] && [ ! -e package.json ]'
check "Release does not build on a pull request" \
  '! sed -n "/^on:/,/^permissions:/p" .github/workflows/release.yml | grep -q "^  pull_request:"'
check "manual Release validates its branch before checkout" \
  'sed -n "/^  validate:/,/^  package:/p" .github/workflows/release.yml | grep -q "Validate release ref"'
check "release.yml fails a release commit that is not on main" \
  'sed -n "/^  validate:/,/^  package:/p" .github/workflows/release.yml | grep -q "merge-base --is-ancestor HEAD origin/main"'
check "the validate job of release.yml checks out full history for the ancestor check" \
  'sed -n "/^  validate:/,/^  package:/p" .github/workflows/release.yml | grep -q "fetch-depth: 0"'
check "the ancestor check has no if, so it runs for tag pushes" \
  '! sed -n "/Check the release commit is on main/,/run:/p" .github/workflows/release.yml | grep -q "if:"'
check "the macOS signing job needs the job that checks the commit" \
  'grep -q MACOS_SIGN_P12 .github/workflows/release.yml && sed -n "/^  package:/,/^  release:/p" .github/workflows/release.yml | grep -q "^    needs: validate$"'
check "the package job of release.yml does not restore target on every runner" \
  '! sed -n "/^  package:/,/^  release:/p" .github/workflows/release.yml | grep -qE "^ +target$"'
check "the package job of release.yml restores target only on Intel and Windows" \
  'sed -n "/^  package:/,/^  release:/p" .github/workflows/release.yml | grep -q "matrix.name.*mac-x64.*win-x64.*target"'
check "the package job of release.yml restores cached file times" \
  'sed -n "/^  package:/,/^  release:/p" .github/workflows/release.yml | grep -q "matrix.py.*scripts/ci-changes.py mtimes"'
check "the Windows release job uses python" \
  'grep -q "win-x64, os: windows-2025, py: python" .github/workflows/release.yml'
check "the Intel macOS release job uses python3" \
  'grep -q "mac-x64, os: macos-26-intel, cache: rust-app-mac-intel, py: python3" .github/workflows/release.yml'
check "the package job of release.yml restores a cargo cache" \
  'sed -n "/^  package:/,/^  release:/p" .github/workflows/release.yml | grep -q "~/.cargo/registry"'
check "Release builds no web dashboard" '! grep -qE "NATAMUX_REQUIRE_WEB|packages/web|pnpm" .github/workflows/release.yml'

# Case 2: the homepage.
check "homepage version is $version" "grep -qx \"const version = '$version'\" $homepage"
check "homepage sets the version once" '[ "$(grep -c "^const version = " "$homepage")" = 1 ]'
check "homepage has no ${prev#v} left" '[ -z "$prev" ] || ! grep -qF "${prev#v}" "$homepage"'
check "homepage installs with install.sh" 'grep -qF "/install.sh | sh" "$homepage"'
# Files are on their own page, so the homepage offers only the install command.
check "homepage links no release file" '! grep -qF "/releases/latest/download/" "$homepage"'
check "download page downloads Natamux-mac-arm64.dmg of the latest release" \
  'grep -qF "/releases/latest/download/" "$download_page" && grep -qF "Natamux-mac-arm64.dmg" "$download_page"'
check "download page has no version" '! grep -qF "$version" "$download_page"'

# Case 3: the release notes.
# The release workflow reads docs/releases/<tag>.md, so a file named 0.1.8.md or v0.1.8.MD is never used.
check "docs/releases has only vX.Y.Z.md files" \
  '! ls docs/releases | grep -qvE "^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?\.md$"'
check "$notes exists" '[ -f "$notes" ]'
[ -f "$notes" ] || finish
check "$notes is the newest release notes" '[ "$(printf "%s\n" "$prev" "$tag" | sort -V | tail -n 1)" = "$tag" ]'
# The release body is copied from the notes when the tag is pushed, so later edits never reach users.
if [ -n "$prev" ] && git rev-parse -q --verify "refs/tags/$prev" >/dev/null; then
  check "docs/releases/$prev.md is as in tag $prev" 'git diff --quiet "$prev" -- "docs/releases/$prev.md"'
else
  skip "docs/releases/$prev.md is as in tag $prev (no such tag here)"
fi
check "$notes starts with an intro line" '[ -n "$(head -n 1 "$notes")" ] && ! head -n 1 "$notes" | grep -q "^#"'
# v0.1.2 is the first version that updates itself, so the intro always names it.
check "$notes intro says the app updates itself from v0.1.2" \
  'head -n 1 "$notes" | grep -qF "If you have v0.1.2 or later, the app updates itself to this version."'
check "$notes has the Guide: line as in $prev" \
  '[ -z "$prev" ] || [ "$(dev_host "$notes" | grep "^Guide: ")" = "$(dev_host "docs/releases/$prev.md" | grep "^Guide: ")" ]'
check "$notes ends with a newline" '[ -z "$(tail -c 1 "$notes")" ]'
check "$notes ends without a blank line" '[ -n "$(tail -n 1 "$notes")" ]'
check "$notes has no trailing spaces" '! grep -q "[[:space:]]$" "$notes"'
check "$notes has sections before ## Download" \
  '[ "$(sed "/^## Download$/,\$d" "$notes" | grep -c "^## ")" -gt 0 ]'
check "$notes has ## Download" 'grep -qx "## Download" "$notes"'
check "$notes has ## Before you open it" 'grep -qx "## Before you open it" "$notes"'
for file in $files; do
  check "$notes names the download $file" 'grep -qF "\`$file\`" "$notes"'
done
check "$notes does not say builds are paused" '! grep -q "builds are paused" "$notes"'
# v0.1.18 brought back every system, so the notes before it have another Download section.
# v1.0.0 is the Rust app, so the install steps of the Electron versions before it differ.
if [ -n "$prev" ] && [ "${prev%%.*}" != "${tag%%.*}" ]; then
  skip "$notes has Download and Before you open it as in $prev (new major version)"
elif [ -n "$prev" ] && grep -qF "Natamux-win-x64.exe" "docs/releases/$prev.md"; then
  check "$notes has Download and Before you open it as in $prev" \
    'diff -q <(dev_host "$notes" | sed -n "/^## Download$/,\$p") <(dev_host "docs/releases/$prev.md" | sed -n "/^## Download$/,\$p") >/dev/null'
else
  skip "$notes has Download and Before you open it as in $prev ($prev has not every system)"
fi
check "$notes closes every code block" '[ $(( $(grep -c "^ *\`\`\`" "$notes") % 2 )) = 0 ]'
for link in $(links_in <"$notes"); do
  check "$notes links to a page: $link" 'link_ok "$link"'
done

# Case 4: the changelog.
check "changelog has one $tag heading" \
  '[ "$(grep -cE "^## ${tag//./\\.} \([0-9]{4}-[0-9]{2}-[0-9]{2}\)$" "$changelog")" = 1 ]'
check "changelog starts with $tag" '[ "$(grep -m 1 "^## v" "$changelog" | cut -d " " -f 2)" = "$tag" ]'
check "changelog $tag has items" '[ "$(grep -c "^- " <<<"$section")" -gt 0 ]'
check "changelog $tag writes items with - only" '! grep -qE "^[*+] " <<<"$section"'
check "changelog $tag writes fixes as Fix:" '! grep -iE "^- fix(ed|es)?:" <<<"$section" | grep -qv "^- Fix:"'
check "changelog has a blank line before each release" \
  'awk "/^## v/ && last != \"\" { bad = 1 } { last = \$0 } END { exit bad }" "$changelog"'
date_of() {
  sed -n "s/^## $1 (\(.*\))\$/\1/p" "$changelog"
}
check "changelog $tag is not dated before $prev" \
  '[ -z "$prev" ] || [ -z "$(date_of "$prev")" ] || ! [[ "$(date_of "$tag")" < "$(date_of "$prev")" ]]'
for link in $(links_in <<<"$section"); do
  check "changelog $tag links to a page: $link" 'link_ok "$link"'
done
if [ -n "$prev" ] && git rev-parse -q --verify "refs/tags/$prev" >/dev/null; then
  check "changelog before $tag is as in tag $prev" \
    'diff -q <(sed -n "/^## $prev /,\$p" "$changelog") \
      <(git show "$prev:$changelog" | sed -n "/^## $prev /,\$p") >/dev/null'
  check "changelog above the releases is as in tag $prev" \
    'diff -q <(sed "/^## v/,\$d" "$changelog") <(git show "$prev:$changelog" | sed "/^## v/,\$d") >/dev/null'
else
  skip "changelog before $tag is as in tag $prev (no such tag here)"
  skip "changelog above the releases is as in tag $prev (no such tag here)"
fi

# Case 5: only what users see, and no banned names.
# "skill" is not on the list: since v0.1.7, skills in stage prompts are a feature users see.
# "CI" is not either: since v0.1.12, Check on CI is a feature users see.
for text in notes section; do
  if [ "$text" = notes ]; then body=$(cat "$notes"); else body=$section; fi
  check "no banned names in the $text" '! grep -qiwE "orca|atlas" <<<"$body"'
  check "no developer-only changes in the $text" \
    '! grep -qwE "#15[247]|[Pp]laywright|E2E|e2e|README|[Bb]enchmarks?|[Ll]anding page" <<<"$body"'
  # A / or - before # is a heading anchor such as /#2-add-a-task, and a backtick is an example such as `#42`.
  check "no PR numbers in the $text" \
    '! grep -qE "(^|[^-/[:alnum:]\`])#[0-9]+|/pull/[0-9]+|\bPR ?[0-9]+" <<<"$body"'
  check "no marketing words in the $text" \
    '! grep -qiwE "powerful|seamless|new and improved|blazing|effortless(ly)?|revolutionary" <<<"$body"'
  # The UI writes labels such as Check for Updates… with one … character.
  check "no ... in bold labels in the $text" '! grep -qF "...**" <<<"$body"'
done

finish
