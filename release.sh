#!/bin/bash
# Builds the release archive for Intel and Apple Silicon, and points the
# Homebrew formula at it. Nothing is uploaded.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)"
plist="$(/usr/bin/plutil -extract CFBundleShortVersionString raw macos/Info.plist)"
if [ "$version" != "$plist" ]; then
  printf 'Cargo.toml says %s but Info.plist says %s.\n' "$version" "$plist" >&2
  exit 1
fi

cargo test --locked --offline
app="$(./build-mac.sh --universal | sed -n 's/^Built: //p')"
name="Arkies-$version"
work="$(/usr/bin/mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/$name"
/usr/bin/ditto "$app" "$work/$name/Arkies.app"
cp README.md "$work/$name/"
if [ -f LICENSE ]; then cp LICENSE "$work/$name/"; fi
archive="dist/$name.tar.gz"
COPYFILE_DISABLE=1 /usr/bin/tar -czf "$archive" -C "$work" "$name"
rm -rf "$(dirname "$app")"

sum="$(/usr/bin/shasum -a 256 "$archive" | cut -d ' ' -f 1)"
/usr/bin/sed -i '' \
  -e "s|/download/v[^/]*/Arkies-.*\.tar\.gz|/download/v$version/$name.tar.gz|" \
  -e "s|sha256 \".*\"|sha256 \"$sum\"|" Formula/arkies.rb
printf 'Archive: %s\nSHA-256: %s\n' "$archive" "$sum"
