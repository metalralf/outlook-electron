# Outlook in Ladybird (experimental)

An experiment, separate from the Tauri app: Outlook on the web in
[Ladybird](https://ladybird.org), the independent browser engine (no Chromium, WebKit or Gecko
code). Ladybird is in **alpha**, so expect breakage.

Ladybird can't be embedded in another app's window (it has no library API like WebKitGTK or
CEF), so this isn't a Tauri build. It's a launcher that opens Outlook in Ladybird's own window
with its own profile, so the sign-in stays separate and survives restarts.

**App mode.** Ladybird has no app mode, so the package adds one: a small library
(`appmode.cpp`, loaded into Ladybird with `LD_PRELOAD`) hides the address bar and the tab strip,
and the launcher switches Ladybird to the window manager's normal title bar. The tab strip comes
back while a second tab is open (a link Outlook opens in a new tab), so you can switch and close
it (Ctrl+Tab, Ctrl+W). `OUTLOOK_APPMODE=0 outlook-ladybird` gives the full browser window back.

## Install on Arch

```bash
cd ladybird
makepkg -si
```

The package bundles Ladybird's official Linux AppImage as it is, compressed (about 120 MB on
disk, against 320 MB unpacked), and runs it through FUSE (`fuse3`); without FUSE the launcher
falls back to unpacking it at each start, which is slower. With it come the app mode library,
the `outlook-ladybird` launcher and an **Outlook (Ladybird)** menu entry. It doesn't touch the Tauri `outlook-tauri` package; both can be installed.

To use a Ladybird you already have instead (AUR `ladybird-git`, the Flatpak), run the launcher
script on its own: it falls back to `ladybird` on `PATH`, then the Flatpak `org.ladybird.Ladybird`.

## Settings

Environment variables for `outlook-ladybird`:

| Variable | Default | |
|---|---|---|
| `OUTLOOK_URL` | `https://outlook.office.com/mail/` | page to open |
| `OUTLOOK_UA` | `Chrome Linux Desktop` | Ladybird User-Agent preset, or `none` |
| `OUTLOOK_PROFILE` | `~/.local/share/outlook-ladybird` | profile directory |
| `OUTLOOK_APPMODE` | `1` | `0` keeps Ladybird's address bar and tabs |
| `LADYBIRD` | bundled AppImage | Ladybird binary to use |

## Updating Ladybird

Ladybird ships a new alpha build every few days. To move to one, set `pkgver` in `PKGBUILD` to its
version and the first `sha256sums` entry to its checksum, both from
<https://download.ladybird.org/releases.json>, then `makepkg -si` again.

## CI

`.github/workflows/ladybird.yml` runs on pushes that touch `ladybird/`: it opens Outlook in the
AppImage under Xvfb and tries Microsoft's sign-in form, and builds, installs and launches this
package on Arch. Screenshots go to the run's artifacts (and, as base64 JPEGs, into the log).

## What works (tested 21-22 Dec 2026, Ladybird 2026.51.2)

22 Dec, package 2026.51.2-2: app mode hides the address bar and tab strip; the AppImage runs
through FUSE with it loaded and Outlook's sign-in reaches the password step; 117 MB installed.
Used day to day since 21 Dec without problems reported.


Tested in CI (Ubuntu 24.04 and Arch containers, Xvfb, CPU painting, no account):

- The package builds, installs and launches on Arch; every bundled library resolves.
- Outlook redirects to Microsoft's sign-in page, which renders correctly.
- The sign-in form works: typing an address and pressing Enter looks the account up and moves
  on to the password page (tried with a made-up outlook.com address).
- Microsoft's sign-in script throws one JavaScript error (`[object RawNativeFunction] is not a
  constructor` in `ConvergedLogin_PCore`), which didn't stop the form.

Not tested, because it needs a real sign-in: your organisation's sign-in steps (MFA,
Authenticator, conditional access that checks the browser) and Outlook's mail app itself after
sign-in, which is the heavy part. Try it with your account and report what breaks.

Known limits: no tray icon or desktop notifications
from this launcher, no passkeys without a Secret Service (gnome-keyring/KeePassXC) running.
