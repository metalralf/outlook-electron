# Outlook desktop (Electron edition)

Outlook on the web in its own desktop window, running on **Arch's system `electron` package**
instead of carrying its own Chromium. The package itself is just the app's few files (about
50 KB); Chromium comes from the `electron` package, which pacman keeps updated and which every
other app built on the same Electron version shares.

For **Windows, macOS and other Linux distros** there are ordinary installers that carry their
own Electron: see [Other platforms](#other-platforms).

Up to v0.3.0 this was a Tauri app with its own bundled Chromium (CEF); that code is still under
the `v0.3.0` tag. The shared-Electron version replaced it because it's noticeably faster.

## What it does

- Opens Outlook on the web (work/school accounts by default)
- Stays signed in across restarts
- Allows desktop notifications for new mail and reminders (and no other permissions)
- Closing the window hides it to the tray; quit from the tray menu
- Links in emails open in your default browser; Microsoft sign-in stays in the app
- Follows the desktop's light/dark setting live
- Window title follows Outlook's page title (folder and unread count)
- Opens faster by keeping Outlook's start page on disk (see [Startup](#startup))
- Launching it twice just brings the existing window forward
- Reports itself as plain Chrome, so Microsoft treats it as a supported browser

## Install on Arch

Download the package from the [latest release](https://github.com/metalralf/outlook-tauri/releases/latest),
then install the downloaded file (pacman won't install straight from the URL, since there's no
`.sig` file):

```bash
curl -LO https://github.com/metalralf/outlook-tauri/releases/download/v0.5.0/outlook-electron-0.5.0-1-any.pkg.tar.zst
sudo pacman -U ./outlook-electron-0.5.0-1-any.pkg.tar.zst
```

### Build it yourself (yay / makepkg)

Everything needed is in the `outlook-electron/` folder, PKGBUILD included, and builds without
downloading anything except Arch's own `electron`:

```bash
cd outlook-electron
yay -Bi .           # or: makepkg -si
```

Or grab a ready package from a CI run (**Actions > Build > Artifacts**):

- `outlook-electron-package`: `sudo pacman -U outlook-electron-*.pkg.tar.zst`
- `outlook-electron-pkgbuild`: the same folder as above, for `yay -Bi .`

It depends on the `electron` package (the newest Electron). To share a version another app of
yours already uses, set `_electron=electron39` (for example) at the top of the PKGBUILD.

Chromium flags (e.g. `--ozone-platform=wayland`) go in `~/.config/electron-flags.conf`, which
Arch's electron launcher reads (`electron39-flags.conf` for `electron39`, and so on).

## Other platforms

Every release on the [Releases page](https://github.com/metalralf/outlook-tauri/releases/latest) carries:

| Platform | File | Notes |
|---|---|---|
| Windows | `outlook-electron-<version>-windows-x64-setup.exe` | Installs for your user only, no admin rights. Not code-signed: SmartScreen may warn (More info > Run anyway). |
| Windows | `outlook-electron-<version>-windows-x64-portable.exe` | Runs without installing. |
| macOS | `outlook-electron-<version>-macos.dmg` | Intel and Apple silicon. Not notarized: allow it once under System Settings > Privacy & Security > Open Anyway. |
| Any Linux | `outlook-electron-<version>-linux-x86_64.AppImage` | `chmod +x`, then run. |
| Debian/Ubuntu | `outlook-electron-<version>-linux-amd64.deb` | `sudo apt install ./<file>` |
| Fedora/openSUSE | `outlook-electron-<version>-linux-x86_64.rpm` | `sudo dnf install ./<file>` |

To build them yourself: `cd outlook-electron && npm ci && npx electron-builder` (for the OS you're on).

## Settings (environment variables)

| Variable | What it does | Default |
|---|---|---|
| `OUTLOOK_URL` | Start page. Personal accounts: `https://outlook.live.com/mail/` | `https://outlook.office.com/mail/` |
| `OUTLOOK_EXTRA_HOSTS` | Comma-separated extra domains to keep in-app, e.g. your company's SSO (`sso.example.com,example.okta.com`) | none |
| `OUTLOOK_THEME` | `light` or `dark` to force one; otherwise it follows the desktop's light/dark setting live | system |
| `OUTLOOK_USER_AGENT` | Override the user agent if Microsoft starts complaining | Chrome's, without the Electron part |
| `OUTLOOK_SAVED_PAGE` | `0` to always fetch the start page from Microsoft | on |

## Light / dark mode

The app reads the desktop's light/dark preference from the freedesktop portal (GNOME, KDE and
others publish it there) and follows changes live. Outlook follows it when its own theme setting
(**Settings > General > Appearance**) is set to follow the system.

## Startup

Outlook's scripts, styles and images carry their version in the file name, and Chromium keeps them
on disk for a year, so they aren't downloaded again until Microsoft changes them. The app also keeps
the small start page that lists them (`start-page.json` in its data folder), opens with it, and
checks for a new one once a day in the background. A new Outlook version is used from the next
launch after that check. The page is fetched without signing in, so it holds no mail or account
data. It is only used with the default start page, not with `OUTLOOK_URL`.

## Graphics

The tray menu's **Graphics info** opens Chromium's `chrome://gpu` page, which shows whether GPU
acceleration is on.

## CI

Every push builds the Arch package in an Arch Linux container (installs it with Arch's `electron`
and starts it on a virtual display) and the Windows, macOS and Linux installers. When the version
has no release yet, a push to `main` publishes them all as the latest release `v<pkgver>`, and a
push to any other branch as a prerelease `electron-v<pkgver>-<pkgrel>`. To ship a new version,
bump `pkgver` in `outlook-electron/PKGBUILD` and `version` in `outlook-electron/package.json`,
then push to `main`.

## Known limits

- **Company sign-in rules:** if your organisation requires a "compliant device", Microsoft only
  accepts Microsoft Edge on Linux. Then this app can't sign in (neither can Firefox or Chrome).
- **Company SSO page opens in your browser instead of the app:** add its domain to
  `OUTLOOK_EXTRA_HOSTS`.
- **Tray icon clicks:** most Linux trays only show the menu (Show / Hide, Reload, Graphics info, Quit).
- **Pop-out windows** (Outlook's "open in new window") are blocked so it stays a single window.
- If no other app uses the same Electron, installing it still pulls in Electron (about 95 MB download, 300 MB installed).
