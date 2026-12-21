#!/bin/sh
# Installs Outlook for Linux (Firefox edition) into $DESTDIR$PREFIX (default /usr).
# Used by the .deb/.rpm build in CI and by the Arch PKGBUILD. A Mozilla-signed helper extension
# is included when firefox/extension.xpi exists (CI signs it when AMO keys are configured).
set -eu
src=$(dirname "$(readlink -f "$0")")
DESTDIR=${DESTDIR:-}
PREFIX=${PREFIX:-/usr}
lib="$DESTDIR$PREFIX/lib/outlook-firefox"

install -Dm755 "$src/bin/outlook-firefox" "$DESTDIR$PREFIX/bin/outlook-firefox"
install -Dm644 "$src/profile/user.js" "$lib/profile/user.js"
install -Dm644 "$src/profile/chrome/userChrome.css" "$lib/profile/chrome/userChrome.css"
install -Dm755 "$src/native-host/outlook-firefox-host" "$lib/native-host/outlook-firefox-host"
install -Dm644 "$src/native-host/outlook_firefox.json.in" "$lib/native-host/outlook_firefox.json.in"
if [ -f "$src/extension.xpi" ]; then
    install -Dm644 "$src/extension.xpi" "$lib/extension.xpi"
fi
install -Dm644 "$src/packaging/outlook-firefox.desktop" \
    "$DESTDIR$PREFIX/share/applications/outlook-firefox.desktop"
install -Dm644 "$src/packaging/outlook-firefox.png" \
    "$DESTDIR$PREFIX/share/icons/hicolor/512x512/apps/outlook-firefox.png"
install -Dm644 "$src/../LICENSE" "$DESTDIR$PREFIX/share/licenses/outlook-firefox/LICENSE"
