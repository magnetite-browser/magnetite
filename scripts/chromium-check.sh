#!/usr/bin/env bash
# Is Magnetite behind on Chromium's security fixes? Compares the Chromium
# version of the latest release with what Chrome serves on the desktop on the
# same branch, and that branch with the one Chrome's Extended Stable channel
# is on (docs/design/security.md, "Chromium's security fixes").
#
#   scripts/chromium-check.sh           # print the issue that is due, or "up to date"
#   scripts/chromium-check.sh --issue   # open, update or close that issue
#
# The Chromium workflow (.github/workflows/chromium.yml) runs it with
# --issue. There is at most one such issue open, with the label
# chromium-update; it closes once a release ships what Chrome serves. Needs
# curl, jq, git and gh.
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

case ${1:-} in
  "" | --issue) ;;
  -h | --help) sed -n '/^set -euo/q; 2,$p' "$0"; exit 0 ;;
  *) die "usage: chromium-check.sh [--issue]" ;;
esac

repo="$(repo_slug)"
cef_repo="${repo%%/*}/magnetite-cef"
label=chromium-update
history=https://versionhistory.googleapis.com/v1/chrome/platforms
fetch() { curl -fsSL --retry 3 "$@"; }

# The CEF build a scripts/cef.sh pins: "156.0.31+ge603d97+chromium-156.0.8078.122".
pin() { sed -n 's/^NAME="cef_binary_\(.*\)"$/\1/p'; }
# "2026-11-23T20:46:40.348612Z" plus $2 days, as "2026-11-26 20:46 UTC".
deadline() { jq -nr --arg t "$1" --argjson d "$2" '$t | sub("\\.[0-9]+Z$"; "Z") | fromdateiso8601 + $d * 86400 | strftime("%Y-%m-%d %H:%M UTC")'; }

# What users run: the latest release. What comes next: the pin on main.
tag="$(gh release view --repo "$repo" --json tagName --jq .tagName)"
released="$(gh api -H 'Accept: application/vnd.github.raw' "repos/$repo/contents/scripts/cef.sh?ref=$tag" | pin)"
released="${released#*+chromium-}"
main_pin="$(pin <"$ROOT/scripts/cef.sh")"
main="${main_pin#*+chromium-}"
[[ $released == *.*.*.* && $main == *.*.*.* ]] || die "no Chromium version in scripts/cef.sh of $tag or main"
branch="${released%.*}" # 156.0.8078
# The branch the next release ships: main's, once main pins a newer one.
next_branch="$branch"
if [[ ${main%.*} != "$branch" ]] && newer "$main" "$released"; then next_branch="${main%.*}"; fi

# Chrome's desktop releases on branch $1 (156.0.8078) in its Stable and
# Extended Stable channels, newest first (other platforms number their
# builds of it apart). A release name reads
# chrome/platforms/<platform>/channels/<channel>/...
served_on() {
  local build="${1##*.}"
  fetch -G "$history/all/channels/all/versions/all/releases" \
    --data-urlencode "filter=version>=$1.0,version<${1%.*}.$((build + 1)).0" \
    --data-urlencode "order_by=version desc" --data-urlencode "pageSize=1000" |
    jq '[.releases[] | (.name | split("/")) as $n
         | select(($n[2] | test("^(win|win64|win_arm64|mac|mac_arm64|linux)$")) and ($n[4] | test("^(stable|extended)$")))
         | {version, start: .serving.startTime}]'
}
served_json="$(served_on "$branch")"
served="$(jq -r '.[0].version // empty' <<<"$served_json")"
[[ -n $served ]] || die "Chrome lists no desktop release of $branch"

# The branch Chrome's Extended Stable channel serves now. A release it lists
# at a rollout fraction of 0 reaches no one yet.
extended="$(fetch -G "$history/mac/channels/extended/versions/all/releases" --data-urlencode "filter=endtime=none" |
  jq -r '[.releases[] | select((.fraction // 1) > 0) | .version] | sort_by(split(".") | map(tonumber)) | last // empty')"

title=""
body=""
if newer "$served" "$released"; then
  # The clock starts with Chrome's first desktop release newer than ours.
  since="$(jq -r --arg r "$released" 'def v: split(".") | map(tonumber);
    [.[] | select((.version | v) > ($r | v)) | .start] | min' <<<"$served_json")"

  # Bugs the Chrome Releases blog reports as exploited in the wild (in a
  # desktop post; the Extended Stable post may only list the CVE) that may be
  # missing from ours: reported since a day before Chrome's first newer
  # release, or fixed by an Extended Stable post on this branch newer than
  # ours. A CVE that an Extended Stable post on this branch up to our version
  # fixed is in.
  feed="$(fetch -G https://chromereleases.googleblog.com/feeds/posts/default -d alt=json -d max-results=50)"
  wild="$(jq -r --arg b "${branch//./\\.}\\.[0-9]+" --arg r "$released" --arg since "$since" '
    def v: split(".") | map(tonumber);
    def text: .content."$t" | gsub("<[^>]*>"; " ");
    def cves: [scan("CVE-[0-9]+-[0-9]+")] | unique;
    def link: .link[] | select(.rel == "alternate") | .href;
    ($since | sub("\\.[0-9]+Z$"; "Z") | fromdateiso8601 - 86400 | strftime("%Y-%m-%d")) as $from
    | [.feed.entry[] | {title: .title."$t", day: .published."$t"[:10], link: link, text: text}] as $posts
    | [$posts[] | select(.title | test("Extended Stable"))
        | {newest: ([.text | scan($b)] | map(v) | max), cves: (.text | cves)} | select(.newest)] as $extended
    | ([$extended[] | select(.newest <= ($r | v)) | .cves[]] | unique) as $have
    | ([$extended[] | select(.newest > ($r | v)) | .cves[]] | unique) as $newer
    | [$posts[] | select(.title | test("for Desktop")) | . as $p | .text | splits("\\. ") | select(test("in the wild")) | cves[]
        | {cve: ., day: $p.day, link: $p.link, recent: ($p.day >= $from)}]
    | map(select((.recent or (.cve as $c | $newer | index($c))) and (.cve as $c | $have | index($c) | not)))
    | unique_by(.cve)
    | map("\(.cve) ([Chrome Releases, \(.day)](\(.link)))") | join(", ")
  ' <<<"$feed")"

  # What the next release has to have: what Chrome serves on its branch.
  # With main on a newer branch, Chrome's newest desktop release there, or
  # main's pin while Chrome serves nothing newer on it.
  goal="$served"
  if [[ $next_branch != "$branch" ]]; then
    goal="$(served_on "$next_branch" | jq -r '.[0].version // empty')"
    newer "${goal:-0}" "$main" || goal="$main"
  fi

  # What magnetite-cef should build: the newest tag of that branch, with the
  # CEF version the bindings are for, as that release's next revision.
  newest_tag="$(git ls-remote --tags https://chromium.googlesource.com/chromium/src "refs/tags/$next_branch.*" |
    sed -n 's#.*refs/tags/\([0-9.]*\)$#\1#p' | sort -V | tail -1)"
  newer "${newest_tag:-0}" "$goal" || newest_tag="$goal"
  cef_version="${main_pin%%+chromium-*}"
  cef_json="$(gh api "repos/$cef_repo/releases?per_page=50")"
  built="$(jq -r --arg b "$next_branch." '[.[].body // "" | capture("chromium-(?<v>[0-9.]+)").v | select(startswith($b))]
    | sort_by(split(".") | map(tonumber)) | last // empty' <<<"$cef_json")"
  # Main's pin is a build of that branch too.
  if [[ ${main%.*} == "$next_branch" ]] && newer "$main" "${built:-0}"; then built="$main"; fi
  revision="$(jq -r --arg c "${cef_version%%+*}" '[.[].tag_name | select(. == $c or startswith($c + "-"))
    | (split("-")[1] // "1" | tonumber)] | (max // 0) + 1' <<<"$cef_json")"

  # "x" when version $1 has what the next release needs.
  box() { if newer "$1" "$goal" || [[ $1 == "$goal" ]]; then echo x; else echo " "; fi; }
  if [[ -n $wild ]]; then
    title="Chromium $served is out, with a fix for a bug exploited in the wild: release by $(deadline "$since" 1)"
  else
    title="Chromium $served is out: release by $(deadline "$since" 3)"
  fi
  body="Chrome serves Chromium $served on the desktop; its first release newer than Magnetite ${tag#v} ($released) came on $(deadline "$since" 0)."
  body+=" The aim is a release within three days of Chrome's, within one day for a bug exploited in the wild (\`docs/design/security.md\`, \"Chromium's security fixes\")."
  if [[ -n $wild ]]; then
    body+=$'\n\n'"Reported exploited in the wild, and maybe not fixed in Magnetite ${tag#v}: $wild."
  fi
  if [[ $next_branch != "$branch" ]]; then
    body+=$'\n\n'"Main is on the newer $next_branch branch already (Chromium $main), which the next release moves to. The steps are for that branch, up to Chromium $goal."
  fi
  if [[ $(box "${built:-0}") == x ]]; then
    body+=$'\n\n'"- [x] magnetite-cef has a build of it (Chromium $built)"
  else
    body+=$'\n\n'"- [ ] magnetite-cef builds the branch's newest tag: \`gh workflow run build.yml -R $cef_repo -f cef_version='$cef_version+chromium-$newest_tag' -f revision=$revision\`"
  fi
  body+=$'\n'"- [$(box "$main")] \`scripts/cef.sh\` on main pins it (now $main)"
  body+=$'\n'"- [ ] a release ships it"
fi

if [[ -n $extended && ${extended%%.*} -gt ${released%%.*} ]]; then
  [[ -n $title ]] || title="Chrome's Extended Stable channel moved to Chromium ${extended%%.*}"
  body+="${body:+$'\n\n'}Chrome's Extended Stable channel serves Chromium $extended; Magnetite ${tag#v} is on the $branch branch, which Chrome stops fixing once its rollout is through."
  if ((${main%%.*} >= ${extended%%.*})); then
    body+=" \`scripts/cef.sh\` on main pins Chromium $main already: the next release moves to it."
    if newer "$extended" "$main"; then body+=" Chrome serves $extended there, newer than that pin."; fi
  else
    body+=" Moving needs CEF's release for the new branch, the bindings for it in the cef-rs fork (ADR-0001, \"Our fork\") and our patches made to apply."
  fi
fi
if [[ -n $title ]]; then
  body+=$'\n\n'"Kept up to date by the Chromium workflow (\`scripts/chromium-check.sh\`); it closes once a release has caught up."
fi

if [[ ${1:-} != --issue ]]; then
  if [[ -n $title ]]; then printf '%s\n\n%s\n' "$title" "$body"; else echo "up to date: Magnetite ${tag#v} is built on Chromium $released, Chrome serves $served on the desktop"; fi
  exit 0
fi

open="$(gh issue list --repo "$repo" --label "$label" --state open --limit 1 --json number,title,body)"
number="$(jq -r '.[0].number // empty' <<<"$open")"
if [[ -z $title ]]; then
  if [[ -n $number ]]; then
    gh issue close "$number" --repo "$repo" --comment "Magnetite ${tag#v} is built on Chromium $released, which has what Chrome serves ($served)."
  fi
elif [[ -z $number ]]; then
  gh label create "$label" --repo "$repo" --color B60205 \
    --description "Chrome has Chromium fixes a Magnetite release does not have yet" >/dev/null 2>&1 || true
  gh issue create --repo "$repo" --label "$label" --title "$title" --body "$body"
elif [[ $(jq -r '.[0].title' <<<"$open") != "$title" ]]; then
  # A new finding: the comment notifies whoever follows the issue.
  gh issue edit "$number" --repo "$repo" --title "$title" --body "$body"
  gh issue comment "$number" --repo "$repo" --body "$title"
elif [[ $(jq -r '.[0].body | gsub("\r"; "")' <<<"$open") != "$body" ]]; then
  gh issue edit "$number" --repo "$repo" --body "$body"
fi
