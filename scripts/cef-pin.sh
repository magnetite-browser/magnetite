#!/usr/bin/env bash
# Pins magnetite-cef's newest build of the CEF version pinned now, once it is
# built on a newer Chromium version of the branch (docs/design/security.md,
# "Chromium's security fixes"): RELEASE, NAME and the SHA-256s in
# scripts/cef.sh, and the release and Chromium version that
# THIRD_PARTY_NOTICES.md and docs/legal/license-compatibility.md name. Every
# archive is downloaded and its attestation checked first (magnetite-cef's
# README, "Checking a release"). Another CEF version needs its Rust bindings
# (ADR-0001, "Our fork") and is pinned by hand.
#
#   scripts/cef-pin.sh        # pin it in this tree
#   scripts/cef-pin.sh --pr   # pin it on the branch build/cef-<release> and open a pull request
#
# The Chromium workflow (.github/workflows/chromium.yml) runs it with --pr
# every hour. It opens one pull request per release: once that one is merged
# or closed, it waits for the next release. Needs curl, jq, git and gh.
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

mode="${1:-}"
case $mode in
  "" | --pr) ;;
  -h | --help) sed -n '/^set -euo/q; 2,$p' "$0"; exit 0 ;;
  *) die "usage: cef-pin.sh [--pr]" ;;
esac

repo="$(repo_slug)"
cef_repo="${repo%%/*}/magnetite-cef"
platforms=(macosarm64 macosx64 linux64 linuxarm64 windows64)
files=(scripts/cef.sh THIRD_PARTY_NOTICES.md docs/legal/license-compatibility.md)
cd "$ROOT"

# Pinned now: 156.0.31-13 and 156.0.31+ge603d97+chromium-156.0.8078.126.
old_release="$(sed -n 's/^RELEASE=//p' scripts/cef.sh)"
old="$(sed -n 's/^NAME="cef_binary_\(.*\)"$/\1/p' scripts/cef.sh)"
[[ -n $old_release && $old == *+chromium-*.*.*.* ]] || die "no RELEASE or NAME in scripts/cef.sh"
cef="${old%%+chromium-*}"
old_chromium="${old##*+chromium-}"

# magnetite-cef's releases of that CEF version: the newest Chromium, then the
# latest revision of it.
releases="$(gh api "repos/$cef_repo/releases?per_page=100")"
read -r release chromium commit < <(jq -r --arg p "cef_binary_$cef+chromium-" '
  [.[] | select((.draft or .prerelease) | not)
    | {tag: .tag_name,
       chromium: ([.assets[].name | select(startswith($p)) | ltrimstr($p) | split("_")[0]] | first),
       commit: ((.body // "") | capture("from (?<c>[0-9a-f]{40})").c // "-")}
    | select(.chromium)]
  | sort_by((.chromium | split(".") | map(tonumber)), (.tag | split("-")[1] // "1" | tonumber))
  | last // empty | "\(.tag) \(.chromium) \(.commit)"' <<<"$releases") || true
if [[ -z ${chromium:-} ]] || ! newer "$chromium" "$old_chromium"; then
  echo "up to date: $old_release (Chromium $old_chromium) is the newest build of CEF ${cef%%+*}"
  exit 0
fi
old_commit="$(jq -r --arg t "$old_release" '.[] | select(.tag_name == $t) | (.body // "") | capture("from (?<c>[0-9a-f]{40})").c // empty' <<<"$releases")"
new="$cef+chromium-$chromium"
branch="build/cef-$release"
title="build: CEF $release (Chromium $chromium)"

if [[ $mode == --pr ]]; then
  existing="$(gh pr list --repo "$repo" --head "$branch" --state all --json state,url --jq '.[0] // empty | "\(.state) \(.url)"')"
  if [[ -n $existing ]]; then
    echo "$release has its pull request: $existing"
    exit 0
  fi
  git diff --quiet HEAD -- "${files[@]}" || die "uncommitted changes in ${files[*]}"
  git switch -c "$branch"
fi

# Every archive: built by magnetite-cef's workflow from its main branch, and
# its SHA-256.
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
sums=""
for platform in "${platforms[@]}"; do
  archive="cef_binary_${new}_${platform}_minimal.tar.bz2"
  log "checking $archive"
  gh release download "$release" --repo "$cef_repo" --pattern "$archive" --dir "$tmp"
  gh attestation verify "$tmp/$archive" --repo "$cef_repo" \
    --signer-workflow "$cef_repo/.github/workflows/build.yml" --source-ref refs/heads/main >/dev/null ||
    die "$archive: no attestation from magnetite-cef's build workflow on main"
  sums+="$platform $(sha256_of "$tmp/$archive") "
  rm "$tmp/$archive"
done

# scripts/cef.sh: the SHA-256 after each platform's ARCHIVE line.
awk -v release="$release" -v name="cef_binary_$new" -v sums="$sums" '
  BEGIN { n = split(sums, s, " "); for (i = 1; i < n; i += 2) sha[s[i]] = s[i + 1] }
  /^RELEASE=/ { $0 = "RELEASE=" release }
  /^NAME="/ { $0 = "NAME=\"" name "\"" }
  /ARCHIVE="\$\{NAME\}_[a-z0-9]+_minimal/ { match($0, /_[a-z0-9]+_minimal/); platform = substr($0, RSTART + 1, RLENGTH - 9) }
  /^ *SHA256=/ && platform != "" {
    if (platform in sha) { sub(/=.*/, "=" sha[platform]); delete sha[platform] }
    else { print "no archive for " platform > "/dev/stderr"; bad = 1 }
    platform = ""
  }
  { print }
  END { for (p in sha) { print "no SHA256 line for " p > "/dev/stderr"; bad = 1 }; exit bad }
' scripts/cef.sh >"$tmp/cef.sh"
cat "$tmp/cef.sh" >scripts/cef.sh

# The notices: the release, and the Chromium version with its tag link.
replace() { # file, old text, new text
  grep -qF -- "$2" "$1" || die "$1 does not name $2"
  awk -v a="$2" -v b="$3" '{
    out = ""
    while ((i = index($0, a)) > 0) { out = out substr($0, 1, i - 1) b; $0 = substr($0, i + length(a)) }
    print out $0
  }' "$1" >"$tmp/replace"
  cat "$tmp/replace" >"$1"
}
replace THIRD_PARTY_NOTICES.md "\`$old_release\`" "\`$release\`"
replace THIRD_PARTY_NOTICES.md "$old_chromium" "$chromium"
replace docs/legal/license-compatibility.md "$old_chromium" "$chromium"
# Google publishes a source tarball for some versions only; the text says
# there is none and when that was checked.
tarball="https://commondatastorage.googleapis.com/chromium-browser-official/chromium-$chromium.tar.xz"
tarball_note=""
if curl -fsIL --retry 3 "$tarball" >/dev/null 2>&1; then
  tarball_note="Google has a source tarball for Chromium $chromium ($tarball): the \"CEF source\" paragraph of \`docs/legal/license-compatibility.md\` says there is none and needs rewording."
  log "$tarball_note"
else
  checked="$(grep -o '(checked [0-9-]*)' docs/legal/license-compatibility.md | head -1)"
  [[ -n $checked ]] || die "docs/legal/license-compatibility.md has no \"(checked <date>)\""
  replace docs/legal/license-compatibility.md "$checked" "(checked $(date -u +%Y-%m-%d))"
fi

if [[ $mode != --pr ]]; then
  log "pinned $release (Chromium $chromium) in ${files[*]}"
  exit 0
fi

git add -- "${files[@]}"
git -c user.name='github-actions[bot]' -c user.email='41898282+github-actions[bot]@users.noreply.github.com' \
  commit -q -m "$title"
git -c credential.helper= -c 'credential.helper=!gh auth git-credential' \
  push -q "https://github.com/$repo.git" "HEAD:refs/heads/$branch"

gitiles=https://chromium.googlesource.com/chromium/src
body="## Problem

Chromium $chromium has fixes that the pinned CEF build lacks ($old_release, Chromium $old_chromium): [$old_chromium..$chromium]($gitiles/+log/$old_chromium..$chromium). magnetite-cef released them as [$release](https://github.com/$cef_repo/releases/tag/$release)."
if [[ -n $old_commit && $commit != - && $commit != "$old_commit" ]]; then
  body+=$'\n\n'"magnetite-cef's own code changed in between too: [${old_commit:0:7}..${commit:0:7}](https://github.com/$cef_repo/compare/$old_commit...$commit)."
fi
body+="

## Solution

Pins $release in \`scripts/cef.sh\`; \`THIRD_PARTY_NOTICES.md\` and \`docs/legal/license-compatibility.md\` name it. Each of the five archives has an attestation from magnetite-cef's build workflow on \`main\`, and \`scripts/cef.sh\` checks its SHA-256."
if [[ -n $tarball_note ]]; then body+=$'\n\n'"$tarball_note"; fi
body+="

## Testing

CI on this branch builds and tests with the new archives on macOS, Linux and Windows. The Chromium workflow starts it: a pull request it opens starts no workflow by itself.

## Checklist

- [x] The title is a conventional commit with a short subject, e.g. \`fix(engine): …\`
- [ ] \`scripts/test.sh\` passes (or explain what you could not run): CI runs it on this branch
- [ ] A screenshot is attached if this changes what the user sees: nothing visible changes
- [x] No real user data in fixtures, screenshots or logs
- [x] Docs and comments updated where behaviour changed

Opened by the Chromium workflow (\`scripts/cef-pin.sh\`)."

gh pr create --repo "$repo" --base main --head "$branch" --title "$title" --body "$body"
gh workflow run ci.yml --repo "$repo" --ref "$branch"
