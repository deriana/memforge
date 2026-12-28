#!/bin/sh
# Builds target/installer/MemForge-<version>-x86_64.AppImage, the window for Linux.
# Build it on an old distribution, because it runs on that one and newer ones.
set -eu
cd "$(dirname "$0")/.."

version="$(cargo metadata --no-deps --locked --format-version 1 |
  python3 -c 'import json, sys
print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "memforge-gui"))')"
out=target/installer
app="$out/MemForge.AppDir"
rm -rf "$app"
mkdir -p "$app/usr/bin" "$app/usr/share/doc/memforge"

cargo build --release --locked -p memforge-gui
cp target/release/memforge-gui "$app/usr/bin/"
cp LICENSE "$app/usr/share/doc/memforge/"
python3 scripts/third-party-licenses.py x86_64-unknown-linux-gnu memforge-gui \
  > "$app/usr/share/doc/memforge/THIRD-PARTY.txt"
cp installer/memforge.desktop "$app/"
cp assets/logo.png "$app/memforge.png"
ln -s usr/bin/memforge-gui "$app/AppRun"

# Both are checked, because they become part of a program that others run.
fetch() {
  curl -fsSL -o "$out/$2" "https://github.com/AppImage/$1"
  echo "$3  $out/$2" | sha256sum -c -
}
fetch appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage appimagetool \
  ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
fetch type2-runtime/releases/download/20251108/runtime-x86_64 runtime \
  2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
chmod +x "$out/appimagetool"
ARCH=x86_64 "$out/appimagetool" --appimage-extract-and-run --no-appstream \
  --runtime-file "$out/runtime" "$app" "$out/MemForge-$version-x86_64.AppImage"
