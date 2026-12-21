#!/bin/sh
# Builds outlook-firefox .deb, .rpm and .tar.gz into $1 (default: dist/).
# Needs dpkg-deb and rpmbuild (Debian/Ubuntu: apt install rpm).
set -eu
here=$(dirname "$(readlink -f "$0")")
src=$(readlink -f "$here/..")
out=$(readlink -f "${1:-dist}")
version=$(cat "$src/VERSION")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"

root="$work/root"
DESTDIR="$root" PREFIX=/usr "$src/install.sh"

# .tar.gz: unpack into / or ~/.local (the launcher finds its files next to itself).
tar -C "$root/usr" --owner=0 --group=0 -czf "$out/outlook-firefox-$version.tar.gz" .

# .deb
deb="$work/deb"
cp -a "$root" "$deb"
mkdir -p "$deb/DEBIAN"
cat > "$deb/DEBIAN/control" <<CONTROL
Package: outlook-firefox
Version: $version
Architecture: all
Maintainer: metalralf <metalralf@users.noreply.github.com>
Depends: firefox | firefox-esr, python3, xdg-utils
Section: mail
Priority: optional
Homepage: https://github.com/metalralf/outlook-tauri
Description: Outlook on the web in its own window, powered by Firefox
 Runs Outlook on the web as a desktop app with the Firefox (Gecko) engine
 that is already installed: no bundled Chromium. Private profile, own
 taskbar icon, no browser toolbars.
CONTROL
dpkg-deb --root-owner-group --build "$deb" "$out/outlook-firefox_${version}_all.deb" >/dev/null

# .rpm
rpmtop="$work/rpm"
mkdir -p "$rpmtop/SPECS"
files=$(cd "$root" && find . -type f -o -type l | sed 's|^\.||' | sort)
cat > "$rpmtop/SPECS/outlook-firefox.spec" <<SPEC
Name: outlook-firefox
Version: $version
Release: 1
Summary: Outlook on the web in its own window, powered by Firefox
License: MIT
URL: https://github.com/metalralf/outlook-tauri
BuildArch: noarch
Requires: firefox, python3, xdg-utils

%description
Runs Outlook on the web as a desktop app with the Firefox (Gecko) engine that is
already installed: no bundled Chromium.

%install
cp -a $root/. %{buildroot}/

%files
$files
SPEC
rpmbuild --quiet --define "_topdir $rpmtop" --define "_rpmdir $out" \
    --define "_build_name_fmt %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm" \
    -bb "$rpmtop/SPECS/outlook-firefox.spec"

ls -l "$out"
