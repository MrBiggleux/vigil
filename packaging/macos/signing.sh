#!/usr/bin/env bash
# Signing and notarization of the macOS application in CI (release.yml); taken from Datanuki.
# Without the APPLE_CERTIFICATE secret, does nothing: ad-hoc signature (vigil-native/tauri.conf.json).
# Steps and secrets: docs/MACOS_SIGNING.md.
#
#   packaging/macos/signing.sh setup    temporary keychain, certificate, variables for Tauri
#   packaging/macos/signing.sh cleanup  removes the temporary keychain and the API key
set -euo pipefail

TEMP="${RUNNER_TEMP:-/tmp}"
KEYCHAIN="$TEMP/vigil-signing.keychain-db"
P12="$TEMP/vigil-certificate.p12"
KEYS="$TEMP/vigil-private-keys"

# Variable for the next steps of the job.
export_env() {
  echo "$1=$2" >> "$GITHUB_ENV"
}

setup() {
  if [[ -z "${APPLE_CERTIFICATE:-}" ]]; then
    echo "::notice::No Apple certificate (APPLE_CERTIFICATE secret): ad-hoc signature, not notarized."
    exit 0
  fi
  umask 077

  # Temporary keychain, unlocked for the job and added to the search list.
  local password identity
  password="$(openssl rand -hex 24)"
  echo "::add-mask::$password"
  printf '%s' "$APPLE_CERTIFICATE" | base64 --decode > "$P12"
  security create-keychain -p "$password" "$KEYCHAIN"
  security set-keychain-settings -lut 21600 "$KEYCHAIN"
  security unlock-keychain -p "$password" "$KEYCHAIN"
  security import "$P12" -P "${APPLE_CERTIFICATE_PASSWORD:-}" -T /usr/bin/codesign -f pkcs12 -k "$KEYCHAIN"
  rm -f "$P12"
  # Otherwise codesign would ask for the permission to use the key (a window, impossible in CI).
  security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$KEYCHAIN" > /dev/null
  # shellcheck disable=SC2046 # list of keychains: one word each
  security list-keychains -d user -s "$KEYCHAIN" $(security list-keychains -d user | tr -d '"')

  identity="$(security find-identity -v -p codesigning "$KEYCHAIN" |
    awk '/Developer ID Application/ && !id { id = $2 } END { print id }')"
  if [[ -z "$identity" ]]; then
    echo "::error::No valid \"Developer ID Application\" certificate in APPLE_CERTIFICATE."
    exit 1
  fi
  # Read by Tauri, before the ad-hoc identity of vigil-native/tauri.conf.json.
  export_env APPLE_SIGNING_IDENTITY "$identity"
  echo "Developer ID Application certificate found."

  # Notarization: App Store Connect API key.
  if [[ -n "${APPLE_API_KEY:-}" && -n "${APPLE_API_ISSUER:-}" && -n "${APPLE_API_PRIVATE_KEY:-}" ]]; then
    local key="$KEYS/AuthKey_${APPLE_API_KEY}.p8"
    mkdir -p "$KEYS"
    printf '%s\n' "$APPLE_API_PRIVATE_KEY" > "$key"
    export_env APPLE_API_ISSUER "$APPLE_API_ISSUER"
    export_env APPLE_API_KEY "$APPLE_API_KEY"
    export_env APPLE_API_KEY_PATH "$key"
    echo "Notarization: App Store Connect API key."
  else
    echo "::error::APPLE_CERTIFICATE is set but not the three APPLE_API_* secrets: macOS would still block the application."
    exit 1
  fi
}

cleanup() {
  if [[ -f "$KEYCHAIN" ]]; then
    security delete-keychain "$KEYCHAIN" || true
  fi
  rm -rf "$KEYS" "$P12"
}

case "${1:-}" in
  setup) setup ;;
  cleanup) cleanup ;;
  *)
    echo "Usage: $0 setup|cleanup" >&2
    exit 2
    ;;
esac
