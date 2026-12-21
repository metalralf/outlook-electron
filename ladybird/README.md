# Outlook in Ladybird (experimental)

An experiment, separate from the Tauri app: Outlook on the web in
[Ladybird](https://ladybird.org), the independent browser engine (no Chromium, WebKit or Gecko
code). Ladybird is in **alpha**, so expect breakage.

Ladybird can't be embedded in another app's window (it has no library API like WebKitGTK or
CEF), so this isn't a Tauri build. It's a launcher that opens Outlook in Ladybird's own window
with its own profile, so the sign-in stays separate and survives restarts. You get Ladybird's
tab bar and address bar; there's no "app mode" in Ladybird yet.

## Install on Arch

```bash
cd ladybird
makepkg -si
```

The package bundles Ladybird's official Linux AppImage (unpacked into `/opt/outlook-ladybird`,
so FUSE isn't needed), the `outlook-ladybird` launcher and an **Outlook (Ladybird)** menu entry.
About 320 MB installed. It doesn't touch the Tauri `outlook-tauri` package; both can be installed.

To use a Ladybird you already have instead (AUR `ladybird-git`, the Flatpak), run the launcher
script on its own: it falls back to `ladybird` on `PATH`, then the Flatpak `org.ladybird.Ladybird`.

## Settings

Environment variables for `outlook-ladybird`:

| Variable | Default | |
|---|---|---|
| `OUTLOOK_URL` | `https://outlook.office.com/mail/` | page to open |
| `OUTLOOK_UA` | `Chrome Linux Desktop` | Ladybird User-Agent preset, or `none` |
| `OUTLOOK_PROFILE` | `~/.local/share/outlook-ladybird` | profile directory |
| `LADYBIRD` | bundled copy | Ladybird binary to use |

## Updating Ladybird

Ladybird ships a new alpha build every few days. To move to one, set `pkgver` in `PKGBUILD` to its
version and the first `sha256sums` entry to its checksum, both from
<https://download.ladybird.org/releases.json>, then `makepkg -si` again.

## CI

`.github/workflows/ladybird.yml` runs on pushes that touch `ladybird/`: it opens Outlook in the
AppImage under Xvfb and tries Microsoft's sign-in form, and builds, installs and launches this
package on Arch. Screenshots go to the run's artifacts (and, as base64 JPEGs, into the log).
