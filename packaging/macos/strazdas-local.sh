#!/bin/bash
# Developer bundle for this Mac. No upload, Developer ID or notarization.
set -euo pipefail
cd "$(dirname "$0")/../.."
export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_OPT_LEVEL=2 CARGO_INCREMENTAL=0
# No server until one is entered in Preferences: the default one is FigCraft's.
export FIGCRAFT_DEFAULT_SERVER=
# The program names its source files; without this it would name the home folder they are in too.
export RUSTFLAGS="--remap-path-prefix=$PWD=strazdas --remap-path-prefix=$HOME/.cargo=cargo --remap-path-prefix=$HOME=home"
cargo build --release --locked -p figcraft
app=target/Strazdas.app/Contents
mkdir -p "$app/MacOS" "$app/Resources" target/Strazdas.iconset
for s in 16 32 128 256 512; do
  cp "packaging/macos/strazdas/figcraft-$s.png" "target/Strazdas.iconset/icon_${s}x${s}.png"
  cp "packaging/macos/strazdas/figcraft-$((s*2)).png" "target/Strazdas.iconset/icon_${s}x${s}@2x.png"
done
iconutil -c icns -o "$app/Resources/Strazdas.icns" target/Strazdas.iconset
# A new file: macOS ends an app whose program changes under it while it is open.
rm -f "$app/MacOS/Strazdas"
cp target/release/figcraft "$app/MacOS/Strazdas"
version=$(awk -F '"' '/^version = "/ {print $2; exit}' Cargo.toml)
sed -e "s/@VERSION@/$version/g" -e "s/@SHORT_VERSION@/$version/g" -e "s/@BUILD_SHA@/$(git rev-parse --short HEAD)-local/g" \
  -e 's|<string>FigCraft</string>|<string>Strazdas</string>|g' -e 's|<string>FigCraft Document</string>|<string>Strazdas Document</string>|g' -e 's|<string>ai.storyteller.figcraft</string>|<string>app.strazdas.mac</string>|' \
  packaging/macos/Info.plist.in >"$app/Info.plist"
cp NOTICE ATTRIBUTION.md LICENSE-MIT LICENSE-APACHE "$app/Resources/"
# The licences of the fonts and of the libraries inside the program.
cargo run -q -p xtask -- strazdas licences "$app/Resources/Licenses"
plutil -lint "$app/Info.plist"
if strings -a "$app/MacOS/Strazdas" | grep -qF "$HOME"; then
  echo "the program still names $HOME" >&2
  exit 1
fi
codesign --force --sign - --timestamp=none target/Strazdas.app
codesign --verify --deep --strict target/Strazdas.app
