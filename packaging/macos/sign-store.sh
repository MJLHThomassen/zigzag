#!/bin/bash
# Only on a fresh macOS Actions runner. Keep the signing identities out of
# the login keychain and the App Store Connect API key out of this step.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
: "${MAC_STORE_TEAM_ID:?}" "${MAC_STORE_PROFILE_BASE64:?}" "${MAC_STORE_CERTS_P12_BASE64:?}"
: "${MAC_STORE_CERTS_PASSWORD:?}" "${MAC_STORE_BUILD_NUMBER:?}"
app=dist/mac-app-store/ZigZag.app
pkg=dist/mac-app-store/ZigZag.pkg
python3 packaging/macos/check-store.py
work=$(mktemp -d "${RUNNER_TEMP:?}/zigzag-sign.XXXXXXXX")
keychain="$work/signing.keychain-db"
cleanup() {
    if [[ -f "$keychain" ]]; then
        security delete-keychain "$keychain" || true
    fi
    rm -rf "$work"
}
trap cleanup EXIT

printf '%s' "$MAC_STORE_PROFILE_BASE64" | base64 -D > "$app/Contents/embedded.provisionprofile"
chmod 644 "$app/Contents/embedded.provisionprofile"
python3 packaging/macos/check-store.py --prepare > "$work/entitlements.plist"
printf '%s' "$MAC_STORE_CERTS_P12_BASE64" | base64 -D > "$work/identities.p12"
password=$(openssl rand -hex 32)
# codesign also looks in the user search list, even with --keychain.
# Preserve the existing entries. Deleting the temporary keychain at exit
# removes its entry from the list.
existing=()
search_list=$(security list-keychains -d user)
while read -r entry; do
    [[ -z "$entry" ]] || existing+=("${entry//\"/}")
done <<< "$search_list"
security create-keychain -p "$password" "$keychain"
security list-keychains -d user -s "$keychain" ${existing[@]+"${existing[@]}"}
security set-keychain-settings -lut 1800 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$work/identities.p12" -k "$keychain" -P "$MAC_STORE_CERTS_PASSWORD" \
    -T /usr/bin/codesign -T /usr/bin/productbuild
unset MAC_STORE_CERTS_PASSWORD MAC_STORE_CERTS_P12_BASE64 MAC_STORE_PROFILE_BASE64
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null
identities=$(security find-identity -v "$keychain")
identity() {
    # Match exactly one certificate of this kind on the expected team.
    printf '%s\n' "$identities" | awk -F '"' -v pattern="$1" -v team="($MAC_STORE_TEAM_ID)" '
        $2 ~ pattern && index($2, team) { name=$2; count++ }
        END { if (count != 1) exit 1; print name }' || {
        echo "Expected one Store identity matching $1 for the configured team" >&2
        exit 1
    }
}
application=$(identity '^(Apple Distribution|3rd Party Mac Developer Application|Mac App Distribution): ')
installer=$(identity '^(3rd Party Mac Developer Installer|Mac Installer Distribution): ')
# The installed app and its signature must be readable by every Mac user.
umask 022
codesign --force --options runtime --sign "$application" --keychain "$keychain" \
    --entitlements "$work/entitlements.plist" "$app"
python3 packaging/macos/check-store.py --signed
productbuild --component "$app" /Applications --sign "$installer" --keychain "$keychain" "$pkg"
pkgutil --check-signature "$pkg"
