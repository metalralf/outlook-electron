#!/bin/sh
# Runs the app on Arch's shared Electron. Chromium flags go in ~/.config/@ELECTRON@-flags.conf
# (read by Arch's electron launcher), e.g. --ozone-platform=wayland.
exec @ELECTRON@ /usr/lib/outlook-electron "$@"
