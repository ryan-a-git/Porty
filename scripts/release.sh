#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${SIGN_IDENTITY:?Set the Developer ID Application identity}"
: "${NOTARY_PROFILE:?Set a notarytool Keychain profile}"
NOTICES="${NOTICES:-docs/ThirdPartyNotices.txt}"
version=$(plutil -extract CFBundleShortVersionString raw Info.plist)
name="Porty-$version-$(uname -m)"
out="${CARGO_TARGET_DIR:-target}/distribution"
mkdir -p "$out"
stage=$(mktemp -d "$out/stage.XXXXXX")
trap 'rm -rf "$stage"' EXIT
./scripts/package.sh
app="$stage/Porty.app"
ditto "${CARGO_TARGET_DIR:-target}/Porty.app" "$app"
cp "$NOTICES" "$app/Contents/Resources/ThirdPartyNotices.txt"
sign() { codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$1"; codesign --verify --strict --verbose=2 "$1"; }
notarize() {
    xcrun notarytool submit "$1" --keychain-profile "$NOTARY_PROFILE" --wait --output-format json > "$1.notary.json"
    test "$(plutil -extract status raw "$1.notary.json")" = Accepted
    xcrun stapler staple "$2"
    xcrun stapler validate "$2"
}
sign "$app"
ditto -c -k --keepParent "$app" "$out/$name.zip"
notarize "$out/$name.zip" "$app"
spctl --assess --type execute --verbose=2 "$app"
ln -s /Applications "$stage/Applications"
dmg="$out/$name.dmg"
hdiutil create -ov -volname Porty -srcfolder "$stage" -format UDZO "$dmg"
sign "$dmg"
notarize "$dmg" "$dmg"
spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"
(cd "$out" && shasum -a 256 "$name.dmg" > "$name.dmg.sha256")
