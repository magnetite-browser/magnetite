#!/usr/bin/env bash
# CI only: put the Developer ID certificate into a temporary keychain and
# export its identity as MACOS_SIGN_IDENTITY for scripts/build.sh. With a
# provisioning profile, write it to a file and export its path as
# MACOS_PROVISIONING_PROFILE.
#
# Env: APPLE_CERTIFICATE_P12_BASE64  base64 of the .p12 (certificate + private key)
#      APPLE_CERTIFICATE_PASSWORD    the .p12's password
#      APPLE_PROVISIONING_PROFILE_BASE64  optional: base64 of the Developer ID
#                                    provisioning profile (passkeys)
#      RUNNER_TEMP, GITHUB_ENV       set by GitHub Actions
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"

: "${APPLE_CERTIFICATE_P12_BASE64:?}" "${APPLE_CERTIFICATE_PASSWORD:?}" "${RUNNER_TEMP:?}" "${GITHUB_ENV:?}"
keychain="$RUNNER_TEMP/magnetite-signing.keychain-db"
p12="$RUNNER_TEMP/magnetite-signing.p12"
password="$(openssl rand -base64 24)"

printf '%s' "$APPLE_CERTIFICATE_P12_BASE64" | base64 --decode >"$p12"
security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 21600 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$p12" -k "$keychain" -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
rm -f "$p12"
# Apple's intermediate that issued the certificate, for the signature's chain:
# GitHub's Macs have it, our Mac does not. From
# https://www.apple.com/certificateauthority/DeveloperIDG2CA.cer
security import "$(dirname "${BASH_SOURCE[0]}")/developer-id-g2.pem" -k "$keychain"
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null
# Search the new keychain first, keep the existing ones.
# shellcheck disable=SC2046 # one word per keychain path
security list-keychains -d user -s "$keychain" $(security list-keychains -d user | tr -d '"')

# Without -v: on our Mac it left the certificate out without saying why. A
# trial signature decides instead, and names the reason if it fails.
identities="$(security find-identity -p codesigning "$keychain")"
identity="$(awk '/Developer ID Application/ { print $2; exit }' <<<"$identities")"
trial="$RUNNER_TEMP/magnetite-signing.trial"
cp /usr/bin/true "$trial"
if [[ -z $identity ]] || ! codesign --force --sign "$identity" --keychain "$keychain" "$trial"; then
  printf '%s\n' "$identities" >&2
  die "no usable Developer ID Application identity in the certificate"
fi
rm -f "$trial"
echo "MACOS_SIGN_IDENTITY=$identity" >>"$GITHUB_ENV"
log "signing identity $identity"

if [[ -n ${APPLE_PROVISIONING_PROFILE_BASE64:-} ]]; then
  profile="$RUNNER_TEMP/magnetite.provisionprofile"
  printf '%s' "$APPLE_PROVISIONING_PROFILE_BASE64" | base64 --decode >"$profile"
  echo "MACOS_PROVISIONING_PROFILE=$profile" >>"$GITHUB_ENV"
  log "provisioning profile for passkeys"
fi
