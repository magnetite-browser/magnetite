#!/usr/bin/env bash
# Pins magnetite-cef's newest build of the CEF version pinned now, once it is
# built on a newer Chromium version of the branch (docs/design/security.md,
# "Chromium's security fixes") or built again on the same one (a later
# revision, 156.0.31-21 after -20, as for a change of magnetite-cef's own):
# RELEASE, NAME and the SHA-256s in scripts/cef.sh, and the release and
# Chromium version that THIRD_PARTY_NOTICES.md and
# docs/legal/license-compatibility.md name. Every archive is downloaded and
# its attestation checked first (magnetite-cef's README, "Checking a
# release"). Another CEF version needs its Rust bindings (ADR-0001, "Our
# fork") and is pinned by hand.
#
#   scripts/cef-pin.sh        # pin it in this tree
#   scripts/cef-pin.sh --pr   # pin it on the branch build/cef-<release> and open a pull request
#
# The Chromium workflow (.github/workflows/chromium.yml) runs it with --pr
# every hour, and magnetite-cef's build starts that workflow once it has
# published a release. With --pr, GH_TOKEN is a token of the GitHub App whose
# slug PIN_APP names: its bot user commits, pushes and opens the pull request,
# which then starts CI like anyone's (one opened with the workflow's own token
# would not). It opens one pull request per release: once that one is merged
# or closed, it waits for the next release. A newer release's pull request
# closes the one before. Needs curl, jq, git and gh.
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
platforms=(macosarm64 macosx64 linux64 linuxarm64 windows64 windowsarm64)
files=(scripts/cef.sh THIRD_PARTY_NOTICES.md docs/legal/license-compatibility.md)
cd "$ROOT"

# Pinned now: 156.0.31-13 and 156.0.31+ge603d97+chromium-156.0.8078.126.
old_release="$(sed -n 's/^RELEASE=//p' scripts/cef.sh)"
old="$(sed -n 's/^NAME="cef_binary_\(.*\)"$/\1/p' scripts/cef.sh)"
[[ $old_release =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9]+)?$ && $old == *+chromium-*.*.*.* ]] ||
  die "no RELEASE (like 156.0.31-20) or NAME in scripts/cef.sh"
cef="${old%%+chromium-*}"
old_chromium="${old##*+chromium-}"

# magnetite-cef's releases of that CEF version that its build workflow made
# (one built by hand has no attestation): the newest Chromium, then the
# latest revision of it. Their names end up in scripts/cef.sh, so only
# versions pass.
releases="$(gh api "repos/$cef_repo/releases?per_page=100")"
pick="$(jq -r --arg p "cef_binary_$cef+chromium-" --arg built "Built by https://github.com/$cef_repo/actions/runs/" '
  [.[] | select((.draft or .prerelease) | not) | select((.body // "") | contains($built))
    | {tag: .tag_name,
       chromium: ([.assets[].name | select(startswith($p)) | ltrimstr($p) | split("_")[0]] | first),
       commit: ((.body // "") | capture("from (?<c>[0-9a-f]{40})").c // "-")}
    | select((.tag | test("^[0-9]+\\.[0-9]+\\.[0-9]+(-[0-9]+)?$")) and (.chromium // "" | test("^[0-9]+(\\.[0-9]+){3}$")))]
  | sort_by((.chromium | split(".") | map(tonumber)), (.tag | split("-")[1] // "1" | tonumber))
  | last // empty | "\(.tag) \(.chromium) \(.commit)"' <<<"$releases")"
read -r release chromium commit <<<"${pick:-- - -}"
# The revision of a release: 21 in 156.0.31-21, 1 without one.
revision() { if [[ $1 == *-* ]]; then echo "${1##*-}"; else echo 1; fi; }
if [[ $chromium != - ]] && newer "$chromium" "$old_chromium"; then
  change=chromium
elif [[ $chromium == "$old_chromium" ]] && ((10#$(revision "$release") > 10#$(revision "$old_release"))); then
  change=cef
else
  echo "up to date: $old_release (Chromium $old_chromium) is the newest build of CEF ${cef%%+*}"
  exit 0
fi
old_commit="$(jq -r --arg t "$old_release" '.[] | select(.tag_name == $t) | (.body // "") | capture("from (?<c>[0-9a-f]{40})").c // empty' <<<"$releases")"
new="$cef+chromium-$chromium"
branch="build/cef-$release"
title="build: CEF $release (Chromium $chromium)"

if [[ $mode == --pr ]]; then
  app="${PIN_APP:-}"
  [[ -n $app ]] || die "--pr needs PIN_APP, the slug of the GitHub App whose token GH_TOKEN is"
  bot="${app}[bot]"
  bot_email="$(gh api "users/$app%5Bbot%5D" --jq .id)+$bot@users.noreply.github.com"
  # This repository's pull request from that branch; one from a fork with
  # the same branch name does not count.
  existing="$(gh pr list --repo "$repo" --head "$branch" --state all --json state,url,isCrossRepository \
    --jq 'map(select(.isCrossRepository | not))[0] // empty | "\(.state) \(.url)"')"
  if [[ -n $existing ]]; then
    read -r state url <<<"$existing"
    echo "$release has its pull request: $state $url"
    exit 0
  fi
  # A branch without a pull request is left from a run that failed after
  # pushing it: pushed again below. One with someone else's commit stays.
  remote="$(git ls-remote "https://github.com/$repo.git" "refs/heads/$branch" | cut -f1)"
  if [[ -n $remote ]]; then
    author="$(gh api "repos/$repo/commits/$remote" --jq .commit.author.email)"
    [[ $author == "$bot_email" ]] || die "the branch $branch exists with a commit by $author and has no pull request"
  fi
  git diff --quiet HEAD -- "${files[@]}" || die "uncommitted changes in ${files[*]}"
  git switch -c "$branch"
fi

# Every archive: built under this name by magnetite-cef's workflow from its
# branch for this CEF branch (magnetite/8078, after Chromium's build number),
# and its SHA-256.
cef_branch="magnetite/$(cut -d. -f3 <<<"$chromium")"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
sums=""
for platform in "${platforms[@]}"; do
  archive="cef_binary_${new}_${platform}_minimal.tar.bz2"
  log "checking $archive"
  gh release download "$release" --repo "$cef_repo" --pattern "$archive" --dir "$tmp"
  sha="$(sha256_of "$tmp/$archive")"
  attested="$(gh attestation verify "$tmp/$archive" --repo "$cef_repo" --format json \
    --signer-workflow "$cef_repo/.github/workflows/build.yml" --source-ref "refs/heads/$cef_branch")" ||
    die "$archive: no attestation from magnetite-cef's build workflow on $cef_branch"
  jq -e --arg n "$archive" --arg d "$sha" 'any(.[].verificationResult.statement.subject[]; .name == $n and .digest.sha256 == $d)' \
    <<<"$attested" >/dev/null || die "$archive: its attestation is for a file of another name"
  sums+="$platform $sha "
  rm "$tmp/$archive"
done

# Every change goes to copies of the files first, which replace them only
# once all of them and the tarball check below went through: a run that
# fails leaves the pin as it was, so the next one tries again.
stage="$tmp/stage"
for f in "${files[@]}"; do
  mkdir -p "$stage/$(dirname "$f")"
  cp "$f" "$stage/$f"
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
' scripts/cef.sh >"$stage/scripts/cef.sh"

# The notices: the release, and the Chromium version with its tag link.
replace() { # file (its copy is changed), old text, new text
  grep -qF -- "$2" "$stage/$1" || die "$1 does not name $2"
  awk -v a="$2" -v b="$3" '{
    out = ""
    while ((i = index($0, a)) > 0) { out = out substr($0, 1, i - 1) b; $0 = substr($0, i + length(a)) }
    print out $0
  }' "$stage/$1" >"$tmp/replace"
  cat "$tmp/replace" >"$stage/$1"
}
# Only the pinned release: the notices name older releases for good too.
replace THIRD_PARTY_NOTICES.md "(release \`$old_release\`)" "(release \`$release\`)"
replace THIRD_PARTY_NOTICES.md "$old_chromium" "$chromium"
replace docs/legal/license-compatibility.md "$old_chromium" "$chromium"
# Google publishes a source tarball for some versions only; the text says
# there is none and when that was checked.
tarball="https://commondatastorage.googleapis.com/chromium-browser-official/chromium-$chromium.tar.xz"
tarball_note=""
status="$(curl -sIL --retry 3 -o /dev/null -w '%{http_code}' "$tarball")" || true
case $status in
  200)
    tarball_note="Google has a source tarball for Chromium $chromium ($tarball): the \"CEF source\" paragraph of \`docs/legal/license-compatibility.md\` says there is none and needs rewording."
    log "$tarball_note"
    ;;
  404)
    checked="$(grep -om1 '(checked [0-9-]*)' "$stage/docs/legal/license-compatibility.md")" ||
      die "docs/legal/license-compatibility.md has no \"(checked <date>)\""
    replace docs/legal/license-compatibility.md "$checked" "(checked $(date -u +%Y-%m-%d))"
    ;;
  *) die "could not tell whether Google has a source tarball for Chromium $chromium (HTTP ${status:-none}): $tarball" ;;
esac
for f in "${files[@]}"; do cat "$stage/$f" >"$f"; done

if [[ $mode != --pr ]]; then
  log "pinned $release (Chromium $chromium) in ${files[*]}"
  exit 0
fi

git add -- "${files[@]}"
git -c user.name="$bot" -c user.email="$bot_email" commit -q -m "$title"
# Forced: a branch that is there already is this workflow's (checked above).
git -c credential.helper= -c 'credential.helper=!gh auth git-credential' \
  push -q "https://github.com/$repo.git" "+HEAD:refs/heads/$branch"

gitiles=https://chromium.googlesource.com/chromium/src
release_link="[$release](https://github.com/$cef_repo/releases/tag/$release)"
compare=""
if [[ -n $old_commit && $commit != - && $commit != "$old_commit" ]]; then
  compare="[${old_commit:0:7}..${commit:0:7}](https://github.com/$cef_repo/compare/$old_commit...$commit)"
fi
if [[ $change == chromium ]]; then
  body="## Problem

Chromium $chromium has fixes that the pinned CEF build lacks ($old_release, Chromium $old_chromium): [$old_chromium..$chromium]($gitiles/+log/$old_chromium..$chromium). magnetite-cef released them as $release_link."
  if [[ -n $compare ]]; then body+=$'\n\n'"magnetite-cef's own code changed in between too: $compare."; fi
elif [[ -n $compare ]]; then
  body="## Problem

The pinned CEF build ($old_release) lacks changes that magnetite-cef made since: $compare. magnetite-cef released them as $release_link, on the same Chromium $chromium."
else
  body="## Problem

magnetite-cef built Chromium $chromium again as $release_link, a later revision than the pinned $old_release."
fi
body+="

## Solution

Pins $release in \`scripts/cef.sh\`; \`THIRD_PARTY_NOTICES.md\` and \`docs/legal/license-compatibility.md\` name it. Each of the six archives has an attestation from magnetite-cef's build workflow on \`$cef_branch\`, and \`scripts/cef.sh\` checks its SHA-256."
if [[ -n $tarball_note ]]; then body+=$'\n\n'"$tarball_note"; fi
body+="

## Testing

CI on this branch builds and tests with the new archives on macOS, Linux and Windows.

## Checklist

- [x] The title is a conventional commit with a short subject, e.g. \`fix(engine): …\`
- [ ] \`scripts/test.sh\` passes (or explain what you could not run): CI runs it on this branch
- [ ] A screenshot is attached if this changes what the user sees: nothing visible changes
- [x] No real user data in fixtures, screenshots or logs
- [x] Docs and comments updated where behaviour changed

Opened by the Chromium workflow (\`scripts/cef-pin.sh\`)."

url="$(gh pr create --repo "$repo" --base main --head "$branch" --title "$title" --body "$body")"
echo "$url"

# This workflow's pull requests for older releases are superseded.
older="$(gh pr list --repo "$repo" --state open --author "app/$app" --json number,headRefName |
  jq -r --arg b "$branch" '.[] | select((.headRefName | startswith("build/cef-")) and .headRefName != $b) | .number')"
for number in $older; do
  gh pr close "$number" --repo "$repo" --delete-branch --comment "Superseded by $url."
done
