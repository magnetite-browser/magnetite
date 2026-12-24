# Shared helpers for the scripts in this folder. Source it, do not run it:
#   source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
# shellcheck shell=bash

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# macOS bundle id of Magnetite.app (project domain magnetitebrowser.org); the
# helpers get "<id>.helper…". Never change it after a release: keychain
# access, macOS preferences and Homebrew's zap list depend on it.
# shellcheck disable=SC2034 # read by the scripts that source this file
BUNDLE_ID="org.magnetitebrowser.magnetite"

log() { printf '==> %s\n' "$*" >&2; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

# A key from [workspace.package] in the root Cargo.toml, e.g. `version`.
workspace_key() {
  awk -v key="$1" '
    /^\[workspace\.package\]/ { inside = 1; next }
    /^\[/ { inside = 0 }
    inside && $1 == key { sub(/^[^"]*"/, ""); sub(/".*$/, ""); print; exit }
  ' "$ROOT/Cargo.toml"
}

workspace_version() { workspace_key version; }

# "owner/repo" of the GitHub repository: GITHUB_REPOSITORY in Actions,
# otherwise taken from `repository` in Cargo.toml.
repo_slug() {
  if [[ -n ${GITHUB_REPOSITORY:-} ]]; then
    printf '%s\n' "$GITHUB_REPOSITORY"
    return
  fi
  local url
  url="$(workspace_key repository)"
  [[ $url == https://github.com/*/* ]] || die "repository in Cargo.toml is not a GitHub URL: $url"
  url="${url#https://github.com/}"
  printf '%s\n' "${url%.git}"
}

# macos | linux | windows (Git Bash), as in the release asset names. Git
# Bash's uname names its environment: MINGW64_NT-… on x86_64, CLANGARM64_NT-…
# on arm64.
host_os() {
  case "$(uname -s)" in
    Darwin) echo macos ;;
    Linux) echo linux ;;
    MINGW* | CLANG* | MSYS* | CYGWIN*) echo windows ;;
    *) die "unsupported OS: $(uname -s)" ;;
  esac
}

# aarch64 | x86_64, Rust's std::env::consts::ARCH names. On Windows the CPU
# Rust builds for: on arm64, Git Bash's own tools run emulated and report
# x86_64. CARGO_BUILD_TARGET (a macOS cross build) names another CPU.
host_arch() {
  local machine
  if [[ -n ${CARGO_BUILD_TARGET:-} ]]; then
    machine="${CARGO_BUILD_TARGET%%-*}"
  elif [[ $(host_os) == windows ]]; then
    machine="$(rustc -vV | sed -n 's/^host: \([^-]*\)-.*/\1/p')"
  else
    machine="$(uname -m)"
  fi
  case "$machine" in
    arm64 | aarch64) echo aarch64 ;;
    x86_64 | amd64) echo x86_64 ;;
    *) die "unsupported CPU: $machine" ;;
  esac
}

# Windows: Git Bash puts its own /usr/bin/link (a Unix tool) ahead of MSVC's
# link.exe, and rustc would call that one. The compiler's folder goes first.
if [[ $(host_os) == windows ]] && command -v cl >/dev/null; then
  PATH="$(dirname "$(command -v cl)"):$PATH"
fi

# Cargo's target folder, as a path this shell can use. With
# CARGO_BUILD_TARGET, the folder in it that Cargo keeps that target's build in.
target_dir() {
  local dir="${CARGO_TARGET_DIR:-$ROOT/target}${CARGO_BUILD_TARGET:+/$CARGO_BUILD_TARGET}"
  if [[ $(host_os) == windows ]]; then dir="$(cygpath -u "$dir")"; fi
  printf '%s\n' "$dir"
}

# The CEF folder the last build of cef-dll-sys used, read from its build
# script output in <target>/<profile>/build. $1 = profile folder. A CEF_PATH
# that is a CEF folder itself (with archive.json, e.g. our own CEF build) is
# the one cef-dll-sys used: the newest output may be from a build without it.
cef_dir() {
  if [[ -n ${CEF_PATH:-} && -f $CEF_PATH/archive.json ]]; then
    printf '%s\n' "$CEF_PATH"
    return
  fi
  local out newest=""
  for out in "$1"/build/cef-dll-sys-*/output; do
    grep -q '^cargo::metadata=CEF_DIR=' "$out" 2>/dev/null || continue
    if [[ -z $newest || $out -nt $newest ]]; then newest="$out"; fi
  done
  [[ -n $newest ]] || die "no CEF build output in $1/build; build magnetite first"
  local dir
  dir="$(sed -n 's/^cargo::metadata=CEF_DIR=//p' "$newest" | tr -d '\r')"
  if [[ $(host_os) == windows ]]; then dir="$(cygpath -u "$dir")"; fi
  [[ -d $dir ]] || die "CEF folder from the build is gone: $dir"
  printf '%s\n' "$dir"
}

# Run a command up to $1 times, a few seconds apart: for steps that fail now
# and then for reasons outside the build (a busy disk image, Apple's servers).
retry() {
  local tries="$1" n=1
  shift
  until "$@"; do
    ((n < tries)) || return 1
    log "try $n of $tries failed: $1; trying again"
    n=$((n + 1))
    sleep 5
  done
}

# Make the macOS disk image $2 of the app $1 (Magnetite.app): the app and a
# link to /Applications to drag it onto, shown as packaging/macos/dmg.DS_Store
# says (tools/dmg-layout.py). A Developer ID in MACOS_SIGN_IDENTITY signs the
# image: Gatekeeper checks the image itself, apart from the app in it.
make_dmg() {
  local app="$1" dmg="$2" identity="${MACOS_SIGN_IDENTITY:--}" stage
  stage="$(dirname "$dmg")/dmg-stage"
  rm -rf "$stage" "$dmg"
  mkdir -p "$stage"
  # ditto keeps symbolic links and signatures intact.
  ditto "$app" "$stage/Magnetite.app"
  ln -s /Applications "$stage/Applications"
  cp "$ROOT/packaging/macos/dmg.DS_Store" "$stage/.DS_Store"
  # LZMA (macOS 10.15 and newer): a quarter smaller than the zip. hdiutil
  # fails now and then with "Resource busy" on CI runners.
  retry 3 hdiutil create -quiet -volname Magnetite -srcfolder "$stage" -fs HFS+ -format ULMO -ov "$dmg"
  rm -rf "$stage"
  if [[ $identity != - ]]; then codesign --force --sign "$identity" --timestamp "$dmg"; fi
}

# Lowercase hex SHA-256 of a file.
sha256_of() {
  if command -v sha256sum >/dev/null; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

# Lowercase hex SHA-1 of a file.
sha1_of() {
  if command -v sha1sum >/dev/null; then
    sha1sum "$1" | cut -d' ' -f1
  else
    shasum -a 1 "$1" | cut -d' ' -f1
  fi
}

# Size of a file in bytes.
size_of() { wc -c <"$1" | tr -d ' '; }

# Whether the dotted version $1 (156.0.8078.126) is newer than $2.
newer() { [[ $1 != "$2" && $(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -1) == "$1" ]]; }

# An OpenSSL 3 binary: Ed25519 with -rawin needs it, and macOS's own
# /usr/bin/openssl is LibreSSL. OPENSSL overrides the choice.
openssl3() {
  local bin
  for bin in "${OPENSSL:-openssl}" openssl /opt/homebrew/opt/openssl@3/bin/openssl /usr/local/opt/openssl@3/bin/openssl; do
    if command -v "$bin" >/dev/null && [[ $("$bin" version) == "OpenSSL "[3-9]* ]]; then
      "$bin" "$@"
      return
    fi
  done
  die "OpenSSL 3 not found (macOS: brew install openssl@3, or set OPENSSL)"
}

# Load the package repository's signing key (MAGNETITE_REPO_KEY, an armored
# GPG secret key) into $GNUPGHOME, which the caller points at a fresh
# folder, and print its fingerprint.
# It must be the key whose public half the packages carry
# (packaging/linux/repo-key.asc): anything else would sign packages that
# installed systems reject.
repo_signing_key() {
  [[ -n ${MAGNETITE_REPO_KEY:-} ]] || die "MAGNETITE_REPO_KEY is not set: refusing to publish unsigned packages"
  [[ -n ${GNUPGHOME:-} ]] || die "repo_signing_key: GNUPGHOME is not set"
  printf '%s\n' "$MAGNETITE_REPO_KEY" | gpg --batch --quiet --import 2>/dev/null
  local fpr shipped
  fpr="$(gpg --batch --with-colons --list-secret-keys | awk -F: '$1 == "fpr" { print $10; exit }')"
  shipped="$(gpg --batch --with-colons --show-keys "$ROOT/packaging/linux/repo-key.asc" | awk -F: '$1 == "fpr" { print $10; exit }')"
  [[ -n $fpr && $fpr == "$shipped" ]] || die "signing key ${fpr:-none} is not the packages' key $shipped"
  printf '%s\n' "$fpr"
}

# Fail unless every rpm given is signed by the packages' key. Checks against
# a throwaway rpm database under $1 that knows only that key.
# _pkgverify_level: by itself, rpm 4 accepts a package without a signature
# ("digests OK", exit code 0).
check_rpm_signatures() {
  local db="$1/rpmdb" rpm
  shift
  mkdir -p "$db"
  rpm --dbpath "$db" --initdb
  rpm --dbpath "$db" --import "$ROOT/packaging/linux/repo-key.asc"
  for rpm in "$@"; do
    rpm --dbpath "$db" --define '_pkgverify_level signature' --checksig "$rpm" >/dev/null ||
      die "$rpm is not signed with the repository key"
  done
}

# Fail unless every deb given has a signature by the packages' key next to
# it (<deb>.asc, from scripts/release/sign-packages.sh). Checks against a
# throwaway keyring under $1 that knows only that key.
check_deb_signatures() {
  local keyring="$1/deb-keyring.gpg" deb
  shift
  gpg --batch --yes --dearmor --output "$keyring" "$ROOT/packaging/linux/repo-key.asc"
  for deb in "$@"; do
    [[ -f $deb.asc ]] || die "$deb has no signature ($deb.asc)"
    gpg --batch --no-default-keyring --keyring "$keyring" --verify "$deb.asc" "$deb" 2>/dev/null ||
      die "$deb is not signed with the repository key"
  done
}
