# Outlook for Linux, Firefox edition (no Chromium)

Outlook on the web in its own desktop window, rendered by the **Firefox (Gecko) engine that is
already installed** on your system. Nothing is bundled: the package is about 25 KB, against
~148 MB for the Chromium (CEF) build, and Firefox updates (speed, security fixes) arrive through
your distribution as usual.

Why Firefox: it is the only non-Chromium engine that is both fast enough for Outlook and supported
by Microsoft. In a side-by-side Speedometer 3 run (same machine, CPU-only), Firefox 162 scored
15.2, Chromium 158 16.5 and WebKitGTK 2.52 8.1. So Firefox runs at roughly 90% of Chromium's speed,
and WebKitGTK, which v0.2.0 used, at roughly half. See the verdict document in the project for the
full comparison.

## What it does

- Opens Outlook on the web (work/school accounts by default) in a window without browser toolbars
- Its own private Firefox profile: stays signed in, separate from your normal Firefox
- Its own taskbar/dock icon (window class `outlook-firefox`, matching the `.desktop` file)
- Notifications for new mail and reminders through Firefox's native notifications (Firefox asks once)
- With the helper extension (see below):
  - links in emails open in your default browser, and Microsoft sign-in stays in the app
  - starting the app again brings the existing window forward instead of opening a second one
- Without the helper extension: links open as tabs in the app window, and the tab bar and
  address bar appear while there is more than one tab

## Install

Requires Firefox (or Firefox ESR), Python 3 and xdg-utils.

- **Arch:** `cd firefox/packaging/aur && makepkg -si` (builds from this checkout, no download)
- **Debian/Ubuntu:** `sudo apt install ./outlook-firefox_<version>_all.deb`
- **Fedora/openSUSE:** `sudo dnf install ./outlook-firefox-<version>-1.noarch.rpm`
- **Anywhere:** unpack `outlook-firefox-<version>.tar.gz` into `~/.local` and run
  `~/.local/bin/outlook-firefox`

Packages come from the **Build (Firefox edition)** workflow on the `no-chromium` branch: open the
run under **Actions** and download the artifact. This branch never makes a release.

Run it from source without installing: `firefox/bin/outlook-firefox`.

## Settings (environment variables)

| Variable | What it does | Default |
|---|---|---|
| `OUTLOOK_URL` | Start page. Personal accounts: `https://outlook.live.com/mail/` | `https://outlook.office.com/mail/` |
| `OUTLOOK_EXTRA_HOSTS` | Comma-separated extra domains to keep in-app, e.g. your company's SSO | none |
| `OUTLOOK_FIREFOX` | Firefox binary to use | `firefox`, then `firefox-esr` |

Light/dark mode follows the desktop, like Firefox does. Everything in `about:config` is available
(open it from a second tab with Ctrl+T), and settings you change there are kept, except the ones
this app sets in `profile/user.js`.

## The helper extension (signing)

Firefox only runs extensions that Mozilla has signed. Signing is free and automatic for a private
("unlisted") extension that is never published on addons.mozilla.org:

1. Sign in at <https://addons.mozilla.org/developers/addon/api/key/> and create an API key.
2. In this repository, add two secrets (**Settings > Secrets and variables > Actions**):
   `AMO_JWT_ISSUER` (the "JWT issuer") and `AMO_JWT_SECRET` (the "JWT secret").
3. Push to `no-chromium` or run the workflow. CI signs `firefox/extension/` and puts the signed
   `extension.xpi` into the packages.

The extension talks to a small native helper (`native-host/outlook-firefox-host`, Python) that does
just two things: open an http(s)/mailto link with `xdg-open`, and pass `OUTLOOK_EXTRA_HOSTS` to the
extension. The launcher registers it for your user in `~/.mozilla/native-messaging-hosts/`.

## How it works

`bin/outlook-firefox` creates a profile in `~/.local/share/outlook-firefox/profile` (snap Firefox:
`~/snap/firefox/common/outlook-firefox/profile`), copies in `profile/user.js` (app-like settings,
no first-run pages or telemetry) and `profile/chrome/userChrome.css` (hides the toolbars), then runs:

```bash
firefox --profile <that profile> --name outlook-firefox --class outlook-firefox <Outlook URL>
```

## Known limits (compared with the Tauri builds)

- **No tray icon / close to tray:** Firefox has no tray icon on Linux. Closing the window quits the
  app, and notifications only arrive while it is open (minimize it instead of closing).
- **Snap Firefox (Ubuntu's default):** the app window works; the helper's link handling needs the
  WebExtensions portal, which not every desktop provides. A Firefox from Mozilla's apt repository or
  a tarball avoids this.
- **Flatpak Firefox:** not detected automatically. `OUTLOOK_FIREFOX` can point at a wrapper script
  that runs `flatpak run org.mozilla.firefox "$@"`, but the profile path has to be one the Flatpak
  can see.
- The window style relies on Firefox's `userChrome.css` support, which Mozilla keeps but doesn't
  guarantee; a Firefox update could need a CSS tweak (the app keeps working either way).
- **Company sign-in rules:** if your organisation requires a "compliant device", Microsoft only
  accepts Edge on Linux, and no wrapper can sign in.
