#!/bin/bash
set -euo pipefail

open_app=0
universal=0
for opt in "$@"; do
  case "$opt" in
    --open) open_app=1 ;;
    --universal) universal=1 ;;
    --help|-h)
      printf '%s\n' 'Usage: ./build-mac.sh [--universal] [--open]'
      exit 0 ;;
    *) printf 'Unknown option: %s\n' "$opt" >&2; exit 2 ;;
  esac
done

if [ "$(uname -s)" != Darwin ]; then
  printf '%s\n' 'The GUI must be linked on a Mac. Run cargo test --locked --offline for portable tests.' >&2
  exit 1
fi
if ! command -v cargo >/dev/null 2>&1 || ! /usr/bin/xcode-select -p >/dev/null 2>&1; then
  printf '%s\n' 'Install Rust 1.85+ and Apple Command Line Tools before building.' >&2
  exit 1
fi

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "$root"
case "$(uname -m)" in
    arm64) host=aarch64-apple-darwin; host_floor=11.0 ;;
    x86_64) host=x86_64-apple-darwin; host_floor=10.13 ;;
    *) printf '%s\n' 'Unsupported Mac architecture.' >&2; exit 1 ;;
esac
export CARGO_TARGET_DIR="$root/target"
build() {
  MACOSX_DEPLOYMENT_TARGET="$2" cargo build --release --locked --offline --target "$1"
}
if [ "$universal" -eq 1 ]; then
  build aarch64-apple-darwin 11.0
  build x86_64-apple-darwin 10.13
else
  build "$host" "$host_floor"
fi

/usr/bin/plutil -lint macos/Info.plist
mkdir -p "$root/dist"
release="$(/usr/bin/mktemp -d "$root/dist/build.XXXXXX")"
app="$release/Arkies.app"
exe="$app/Contents/MacOS/arkies"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
/bin/cp macos/Info.plist "$app/Contents/Info.plist"
/bin/cp macos/resources/Arkies.icns macos/resources/*.png "$app/Contents/Resources/"
if [ "$universal" -eq 1 ]; then
  /usr/bin/lipo -create \
    "$CARGO_TARGET_DIR/aarch64-apple-darwin/release/arkies" \
    "$CARGO_TARGET_DIR/x86_64-apple-darwin/release/arkies" -output "$exe"
  /usr/bin/lipo "$exe" -verify_arch arm64 x86_64
  /bin/chmod 0755 "$exe"
else
  /usr/bin/install -m 0755 "$CARGO_TARGET_DIR/$host/release/arkies" "$exe"
fi
# Ad-hoc signing of a locally built bundle is not distribution or notarization.
/usr/bin/codesign --force --sign - --timestamp=none "$app"
/usr/bin/codesign --verify --strict "$app"
"$exe" --version
printf 'Built: %s\n' "$app"
if [ "$open_app" -eq 1 ]; then
  /usr/bin/open "$app"
fi
