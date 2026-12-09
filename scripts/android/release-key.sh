#!/usr/bin/env bash
# Decodes and checks the Android release key from the environment (the PYXEE_ANDROID_* secrets) and says plainly what
# is wrong with it, without printing any of it. With `--export`, writes what Gradle reads (app/build.gradle.kts) to
# $GITHUB_ENV. Used by android-build.yml and android-key-check.yml.
#   KEYSTORE_BASE64 KEYSTORE_PASSWORD KEY_ALIAS KEY_PASSWORD [REQUIRE_KEY=true] release-key.sh [--export]
set -uo pipefail
out="${RUNNER_TEMP:-/tmp}/release.jks"
fail() {
  echo "::error::$1 (docs/android.md, \"Signing\")"
  exit 1
}

if [ -z "${KEYSTORE_BASE64:-}" ]; then
  if [ "${REQUIRE_KEY:-false}" = "true" ]; then
    fail "A release needs the PYXEE_ANDROID_KEYSTORE_BASE64, PYXEE_ANDROID_KEYSTORE_PASSWORD, PYXEE_ANDROID_KEY_ALIAS and PYXEE_ANDROID_KEY_PASSWORD secrets. APKs signed with a throwaway key could never be updated in place, so none are published"
  fi
  echo "::notice::No release key in this repository: the APKs are signed with a throwaway debug key (installable, but they cannot update another build in place)."
  exit 0
fi
[ -n "${KEYSTORE_PASSWORD:-}" ] || fail "PYXEE_ANDROID_KEYSTORE_PASSWORD is empty"
[ -n "${KEY_ALIAS:-}" ] || fail "PYXEE_ANDROID_KEY_ALIAS is empty"
[ -n "${KEY_PASSWORD:-}" ] || fail "PYXEE_ANDROID_KEY_PASSWORD is empty"

# A copy from a terminal can carry line breaks or spaces: only the base64 alphabet is kept.
b64="$(printf '%s' "$KEYSTORE_BASE64" | tr -cd 'A-Za-z0-9+/=')"
if [ "${#b64}" -ne "${#KEYSTORE_BASE64}" ]; then
  echo "::notice::PYXEE_ANDROID_KEYSTORE_BASE64 had $(( ${#KEYSTORE_BASE64} - ${#b64} )) characters that are not base64 (line breaks or spaces); they were left out."
fi
[ $(( ${#b64} % 4 )) -eq 0 ] || fail "PYXEE_ANDROID_KEYSTORE_BASE64 is ${#b64} characters long, not a multiple of 4: part of it is missing (copy the whole of pyxee-release.jks.b64)"
printf '%s' "$b64" | base64 -d > "$out" 2>/dev/null || fail "PYXEE_ANDROID_KEYSTORE_BASE64 is not valid base64"
echo "The keystore is $(wc -c < "$out") bytes (from ${#b64} base64 characters)."

alias_trimmed="$(printf '%s' "$KEY_ALIAS" | tr -d '[:space:]')"
[ "$alias_trimmed" = "$KEY_ALIAS" ] || echo "::warning::PYXEE_ANDROID_KEY_ALIAS has spaces or a line break around it; they were left out."
KEY_ALIAS="$alias_trimmed"

if ! report="$(keytool -list -keystore "$out" -storepass "$KEYSTORE_PASSWORD" 2>&1)"; then
  case "$report" in
    *"password was incorrect"* | *"tampered with"* | *"BadPadding"*)
      fail "PYXEE_ANDROID_KEYSTORE_PASSWORD does not open the keystore (check for a typo, or a space or line break pasted with it)" ;;
    *"Invalid keystore format"* | *"Unrecognized keystore format"* | *"DerInputStream"* | *"EOFException"*)
      fail "PYXEE_ANDROID_KEYSTORE_BASE64 decodes, but not to a keystore: it is probably cut short or not the .b64 of pyxee-release.jks" ;;
    *)
      fail "keytool could not read the keystore: $(printf '%s' "$report" | head -n 3 | tr '\n' ' ')" ;;
  esac
fi
if ! keytool -list -keystore "$out" -storepass "$KEYSTORE_PASSWORD" -alias "$KEY_ALIAS" > /dev/null 2>&1; then
  names="$(printf '%s\n' "$report" | sed -n 's/^\([^,]*\), .*PrivateKeyEntry.*$/\1/p' | tr '\n' ' ')"
  fail "The keystore has no key called \"$KEY_ALIAS\" (PYXEE_ANDROID_KEY_ALIAS); it has: ${names:-none}"
fi
# PKCS12, keytool's format since Java 9, has one password for the store and its keys: the store's is used.
if printf '%s' "$report" | head -n 3 | tr '[:lower:]' '[:upper:]' | awk '/KEYSTORE TYPE: PKCS12/ { found = 1 } END { exit !found }'; then
  if [ "$KEY_PASSWORD" != "$KEYSTORE_PASSWORD" ]; then
    echo "::warning::PYXEE_ANDROID_KEY_PASSWORD differs from PYXEE_ANDROID_KEYSTORE_PASSWORD; this keystore (PKCS12) has one password, so the keystore's is used."
  fi
  KEY_PASSWORD="$KEYSTORE_PASSWORD"
fi
echo "The release key \"$KEY_ALIAS\" opens and is ready for signing."

if [ "${1:-}" = "--export" ] && [ -n "${GITHUB_ENV:-}" ]; then
  {
    echo "PYXEE_ANDROID_KEYSTORE=$out"
    echo "PYXEE_ANDROID_KEYSTORE_PASSWORD=$KEYSTORE_PASSWORD"
    echo "PYXEE_ANDROID_KEY_ALIAS=$KEY_ALIAS"
    echo "PYXEE_ANDROID_KEY_PASSWORD=$KEY_PASSWORD"
  } >> "$GITHUB_ENV"
fi
