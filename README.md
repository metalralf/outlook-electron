# Outlook for Linux (Tauri)

Outlook on the web in its own desktop window, rendered by Chromium through Tauri's CEF runtime
(Tauri 3, currently alpha). Up to v0.2.0 it used the system's WebKitGTK, which was small but too
slow for Outlook; Chromium makes it as fast as Outlook in Chrome/Edge, at a ~106 MB download
(~315 MB installed, almost all of it Chromium's core library).

## What it does

- Opens Outlook on the web (work/school accounts by default)
- Stays signed in across restarts
- Allows desktop notifications for new mail and reminders (and no other permissions)
- Closing the window hides it to the tray; quit from the tray menu
- Links in emails open in your default browser; Microsoft sign-in stays in the app
- Window title follows Outlook's page title
- Launching it twice just brings the existing window forward

## Build

Needs Rust, Node.js and GTK 4 development files (Debian/Ubuntu: `libgtk-4-dev`). The first build
downloads Chromium (CEF, about 1 GB) into `~/.cache/tauri-cef`.

```bash
npx @tauri-apps/cli@3.0.0-alpha.7 build   # .deb / .rpm / .AppImage in src-tauri/target/release/bundle/
```

## Downloads / CI

After `tauri build`, `packaging/slim-deb.sh` slims the `.deb`: it drops the Chromium parts
Outlook never uses (SwiftShader software WebGL and its Vulkan loader, a WebKitGTK GStreamer
plugin) and repacks with xz instead of gzip. CI runs it on every build.

Pushes to `claude/*` experiment branches publish a **prerelease** (`preview-<name>`, replaced on
each push) with that branch's packages, so a branch can be tried without merging it.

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
| `OUTLOOK_USER_AGENT` | Override the user agent if Microsoft starts complaining | Chromium's own |

## Light / dark mode

The app follows your desktop's light/dark preference (GNOME, KDE and others publish it through
the freedesktop portal) and switches live. Chromium reports it as CSS `prefers-color-scheme`, so
Outlook follows it when Outlook's own theme setting (**Settings > General > Appearance**) is set to
follow the system. If Outlook stays light, pick its dark mode there by hand.

## Graphics

The tray menu's **Graphics info** opens Chromium's `chrome://gpu` page, which shows whether GPU
acceleration is on.

## Known limits

- **Company sign-in rules:** if your organisation requires a "compliant device", Microsoft only
  accepts Microsoft Edge on Linux. Then this app can't sign in (neither can Firefox or Chrome).
  Quick check: if Outlook works for you in Firefox, it should work here.
- **Company SSO page opens in your browser instead of the app:** add its domain to
  `OUTLOOK_EXTRA_HOSTS`.
- **Tray icon clicks:** on Linux the tray only has a menu (Show / Hide, Reload, Graphics info, Quit); clicking
  the icon itself does nothing. That's how Linux app indicators work.
- **Pop-out windows** (Outlook's "open in new window") are blocked so it stays a single window.
- Built on Tauri 3 alpha and its CEF runtime: expect the odd rough edge until Tauri 3 is stable.
- Size: about 140 MB installed, since it carries its own Chromium.
