# Outlook for Linux (Tauri)

Outlook on the web in its own desktop window. It uses the system's WebKitGTK instead of
bundling Chromium, so it's a few MB instead of the ~100+ MB of the Electron wrappers.

## What it does

- Opens Outlook on the web (work/school accounts by default)
- Presents itself to Microsoft as Firefox on Linux, so you get the full Outlook instead of the
  "legacy browser" light version that WebKitGTK's own user agent triggers
- Allows desktop notifications for new mail and reminders (and no other permissions)
- Closing the window hides it to the tray; quit from the tray menu
- Links in emails open in your default browser; Microsoft sign-in stays in the app
- Window title follows Outlook's page title
- Launching it twice just brings the existing window forward

## Build

Dependencies (Debian/Ubuntu; other distros: see https://v2.tauri.app/start/prerequisites/):

```bash
sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev \
  libxdo-dev libssl-dev build-essential pkg-config
cargo install tauri-cli --version "^2"
```

Run it:

```bash
cd src-tauri
cargo run              # dev build
cargo tauri build      # release + .deb / .rpm / .AppImage in target/release/bundle/
```

## Downloads / CI

Every push to `main` builds `.deb`, `.rpm` and `.AppImage` on GitHub Actions; grab them from the
run's **Artifacts**.

**Releases happen automatically.** When a push to `main` carries a version (in
`src-tauri/tauri.conf.json`) that has no release yet, the Build run creates the tag `v<version>`
and a GitHub release with these files attached:

- `outlook-tauri_<version>_amd64.deb`
- `outlook-tauri-<version>.x86_64.rpm`
- `outlook-tauri_<version>_amd64.AppImage`
- `SHA256SUMS`

So to ship a new version, bump `version` in `src-tauri/tauri.conf.json` (and `src-tauri/Cargo.toml`)
and push. Pushes that don't change the version just build.

Manual fallback: **Actions > Release > Run workflow** releases any version you type in.
It refuses a version that's already been released. (Publishing a release by hand under
**Releases > Draft a new release** still works too; the Build workflow attaches the files then.)

## Arch Linux (yay / makepkg)

`packaging/aur/` has a PKGBUILD for **outlook-tauri-bin**, which repackages the `.deb` from a
GitHub release. Once a release exists:

```bash
cd packaging/aur
updpkgsums          # fills in the .deb checksum (from pacman-contrib)
yay -Bi .           # or: makepkg -si
```

While this repo is private the download link needs a login, so first save
`outlook-tauri_<version>_amd64.deb` from the release page into `packaging/aur/`; makepkg then uses
that file instead of downloading it.

When it's on the AUR it'll just be `yay -S outlook-tauri-bin`.

## Settings (environment variables)

| Variable | What it does | Default |
|---|---|---|
| `OUTLOOK_URL` | Start page. Personal accounts: `https://outlook.live.com/mail/` | `https://outlook.office.com/mail/` |
| `OUTLOOK_EXTRA_HOSTS` | Comma-separated extra domains to keep in-app, e.g. your company's SSO (`sso.example.com,example.okta.com`) | none |
| `OUTLOOK_THEME` | `light` or `dark` to force one; otherwise it follows the desktop's light/dark setting live | system |
| `OUTLOOK_GPU` | `auto` lets WebKit decide, `off` forces CPU rendering | GPU always on |
| `OUTLOOK_SMOOTH_SCROLLING` | `1` turns WebKit's animated scrolling back on (it's off because it feels laggy) | off |
| `OUTLOOK_SAFE_GRAPHICS` | `1` disables WebKit's DMABUF renderer: fixes blank/flickering windows on some (mostly NVIDIA) setups, but is slower | off |
| `OUTLOOK_USER_AGENT` | Override the user agent if Microsoft starts complaining | Firefox 146 on Linux |

## Light / dark mode

The app follows your desktop's light/dark preference (GNOME, KDE and others publish it through
the freedesktop portal) and switches live. The page reports it as CSS `prefers-color-scheme`, so
Outlook follows it when Outlook's own theme setting (**Settings > General > Appearance**) is set to
follow the system. If Outlook stays light, pick its dark mode there by hand.

## Speed

WebKitGTK is noticeably slower than Chromium on a heavy page like Outlook. The app turns GPU
rendering on and animated scrolling off, which helps most. If it still feels slow, open the tray
menu's **Graphics info** window: if "Hardware accelerated" or the DMABUF renderer shows as
disabled, your GPU driver setup is the bottleneck. NVIDIA on Wayland gets
`__NV_DISABLE_EXPLICIT_SYNC=1` automatically.

## Known limits

- **Company sign-in rules:** if your organisation requires a "compliant device", Microsoft only
  accepts Microsoft Edge on Linux. Then this app can't sign in (neither can Firefox or Chrome).
  Quick check: if Outlook works for you in Firefox, it should work here.
- **Company SSO page opens in your browser instead of the app:** add its domain to
  `OUTLOOK_EXTRA_HOSTS`.
- **Tray icon clicks:** on Linux the tray only has a menu (Show / Hide, Reload, Graphics info, Quit); clicking
  the icon itself does nothing. That's how Linux app indicators work.
- **Pop-out windows** (Outlook's "open in new window") are blocked so it stays a single window.
- Rendering is WebKit, so very rarely something may look slightly different from Chrome/Firefox.
