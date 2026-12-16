#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo build --locked --release
target_dir="${CARGO_TARGET_DIR:-target}"
app="$target_dir/Porty.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp assets/Porty.icns LICENSE "$app/Contents/Resources/"
cp "$target_dir/release/porty" "$app/Contents/MacOS/porty"
cp Info.plist "$app/Contents/Info.plist"
codesign --force --sign - "$app"
printf 'Created %s\n' "$app"
