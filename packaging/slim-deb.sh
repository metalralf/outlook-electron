#!/usr/bin/env bash
# Slims the .deb that `tauri build` makes: drops the parts of Chromium (CEF) Outlook never uses,
# then repacks with xz (the Tauri bundler uses gzip). Usage: packaging/slim-deb.sh <file.deb>
# The .deb is replaced in place.
set -euo pipefail

deb=$(realpath "$1")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

dpkg-deb -R "$deb" "$work/pkg"
app="$work/pkg/usr/share/Outlook"
[ -f "$app/libcef.so" ] || { echo "no libcef.so in $deb: layout changed?" >&2; exit 1; }

# - SwiftShader: Chromium's software GPU, only a fallback for WebGL when there's no usable GPU
#   driver. Outlook doesn't use WebGL; page drawing falls back to Chromium's own software
#   compositor without it. libvulkan.so.1 is the Vulkan loader that came with it (and still
#   had its debug info); Chromium on Linux draws with OpenGL, and the system's loader is used
#   if Vulkan is ever turned on.
# - libgsttauriasset.so: a GStreamer plugin for the WebKitGTK runtime; Chromium plays media itself.
rm -fv "$app/libvk_swiftshader.so" "$app/vk_swiftshader_icd.json" "$app/libvulkan.so.1"
rm -rfv "$work/pkg/usr/lib/Outlook/gstreamer-1.0"
rmdir --ignore-fail-on-non-empty "$work/pkg/usr/lib/Outlook" "$work/pkg/usr/lib" 2>/dev/null || true

# Belt and braces: strip anything that still carries symbols (libcef.so already comes stripped).
find "$app" -type f \( -name '*.so*' -o -name outlook-tauri \) -exec strip --strip-unneeded {} +

# Keep the control data honest: file checksums and installed size.
(cd "$work/pkg" && find usr -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums)
size=$(du -sk --exclude=DEBIAN "$work/pkg" | cut -f1)
sed -i "s/^Installed-Size: .*/Installed-Size: $size/" "$work/pkg/DEBIAN/control"

dpkg-deb --root-owner-group -Zxz -z9 --threads-max="$(nproc)" -b "$work/pkg" "$deb.new" 2>/dev/null \
  || dpkg-deb --root-owner-group -Zxz -z9 -b "$work/pkg" "$deb.new"
mv "$deb.new" "$deb"
ls -l "$deb"
