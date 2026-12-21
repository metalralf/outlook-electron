# Outlook Native (Microsoft Graph)

A small native mail client for **work and school Microsoft 365 accounts** on Linux. Instead of running
Outlook on the web, it talks to Microsoft Graph directly and draws its own simple three-pane UI
(Tauri 2 with the system WebKitGTK, no bundled browser), so it starts fast and stays light:
the binary is a few MB and it idles at a fraction of a browser's memory.

> This branch is one of several takes on "Outlook on Linux". `main` holds the Outlook-on-the-web
> window; this branch is the Graph client.

## What it does (v0.1)

- Signs in with your Microsoft account in your normal browser (OAuth 2.0 authorization code + PKCE)
  and stays signed in; the sign-in is kept in the desktop keyring
- Folder list with unread counts, including subfolders
- Message list with paging and per-folder search
- Reads HTML mail safely: no scripts, and pictures from the internet are blocked until you click
  **Show pictures** (they're how senders track opens). Embedded pictures show normally.
- Attachments: click to save into Downloads
- New message, Reply, Reply all, Forward (plain text; Outlook quotes the original underneath)
- Mark unread, Delete (moves to Deleted Items; deleting from there is permanent after a confirm)
- Desktop notification for new mail in the Inbox (checked every minute)
- Follows the desktop's light/dark setting, live
- Closing the window keeps it running in the tray so notifications keep coming; quit from the tray menu
- Shortcuts: `Ctrl+N` new message, `F5` refresh, `Delete` delete

Not yet: calendar, contacts, rich-text compose, attachments on outgoing mail, drafts, offline cache,
moving mail between folders. Those are all reachable through the same Graph API.

## Before you can sign in: the app registration

Every app that reads Microsoft 365 mail through Graph signs in **as an app registered in Microsoft
Entra ID** (formerly Azure AD), and your organisation decides which apps may read mailboxes. This is
the one step that may need your IT department. There's no way around it that doesn't involve
borrowing another company's app identity.

### What to ask for (or do yourself)

Create an app registration (Entra admin center > **Identity > Applications > App registrations > New
registration**):

1. **Name:** anything, e.g. "Outlook Native".
2. **Supported account types:** "Accounts in this organizational directory only" is enough.
3. **Redirect URI:** platform **Public client/native (mobile & desktop)**, value `http://localhost`.
   (Or later: **Authentication > Add a platform > Mobile and desktop applications**.)
4. **Authentication > Advanced settings > Allow public client flows: Yes.** No client secret is
   used or needed.
5. **API permissions > Add a permission > Microsoft Graph > Delegated:** `User.Read`,
   `Mail.ReadWrite`, `Mail.Send`, `offline_access` (plus `openid` and `profile`, which are usually there already).

Then copy its **Application (client) ID** and **Directory (tenant) ID** from the Overview page and
paste them into the app's first-run screen.

### Will my company let me?

That depends on two tenant settings, both of which only an admin can change:

- **Can users register apps?** (Entra > Users > User settings > "Users can register applications").
  It's on by default, so you can often do steps 1 to 5 yourself at https://entra.microsoft.com.
  If it's off, IT has to create the registration.
- **Can users consent to the permissions?** Many companies only let users consent to "low risk"
  permissions, or to none. `Mail.ReadWrite` and `Mail.Send` usually aren't on that list. If the
  sign-in page says "Need admin approval", IT has to open the registration's **API permissions**
  and click **Grant admin consent for <your organisation>**. That's a one-click, reversible action
  that only covers your users' *own* mailboxes (they're delegated permissions, not access to
  everyone's mail).

A suggested message for IT:

> I'd like to use a desktop mail client on Linux that reads my own mailbox through Microsoft Graph.
> Could you create (or approve) a public-client app registration with redirect URI
> `http://localhost` and delegated Graph permissions User.Read, Mail.ReadWrite, Mail.Send and
> offline_access, and grant admin consent? It only accesses the signed-in user's own mail. No
> client secret and no application permissions are involved.

Other things IT policies can block (the app explains each error when it happens):

- **Conditional Access** requiring a compliant or managed device. Microsoft only treats Edge with
  Intune as compliant on Linux, so no third-party client can sign in then (the browser-based
  Outlook in `main` can't either).
- **"Assignment required"** on the app: IT adds you under Enterprise applications > Users and groups.

### Settings

The first-run screen stores the IDs in `~/.config/outlook-native/config.json`. **Change app
registration** on the sign-in screen edits them. Environment variables override the file:

| Variable | What it does | Default |
|---|---|---|
| `OUTLOOK_CLIENT_ID` | Application (client) ID | from the setup screen |
| `OUTLOOK_TENANT` | Directory (tenant) ID or domain, or `organizations` | `organizations` |
| `OUTLOOK_POLL_SECONDS` | How often to check the Inbox for new mail (min 15) | `60` |
| `OUTLOOK_THEME` | `light` or `dark` to force one | follows the desktop |
| `OUTLOOK_NO_TRAY` | Set to anything to quit when the window closes (no tray icon) | tray on |

The sign-in (a refresh token) goes into the Secret Service keyring (GNOME Keyring, KWallet,
KeePassXC). Without a keyring it's kept in `~/.config/outlook-native/refresh-token`, readable only
by you. **Sign out** removes it.

## Install

### Arch Linux

Every push builds an Arch package in CI: open the run under **Actions > Build**, download
**outlook-native-arch-…** from Artifacts, unzip it and install:

```bash
sudo pacman -U outlook-native-0.1.0-1-x86_64.pkg.tar.zst
```

Or build it yourself from this checkout:

```bash
cd packaging/arch
makepkg -si
```

### Debian / Ubuntu / Fedora / anything (AppImage)

The same run's **outlook-native-deb-rpm-appimage-…** artifact has a `.deb`, an `.rpm` and an AppImage.

## Build from source

Needs Rust, Node.js (only for the Tauri CLI) and WebKitGTK 4.1 development files
(Debian/Ubuntu: `libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev`; Arch:
`webkit2gtk-4.1 libayatana-appindicator`).

```bash
npx @tauri-apps/cli@2 dev     # run it
npx @tauri-apps/cli@2 build   # .deb / .rpm / AppImage in src-tauri/target/release/bundle/
```

The UI is plain HTML/CSS/JS in `ui/` (no build step). The Rust side (`src-tauri/src/`) does the
sign-in (`auth.rs`), every Graph call (`graph.rs`, limited to the signed-in user's own `/me` data;
the UI never sees a token), new-mail checks (`mailwatch.rs`) and light/dark (`theme.rs`).
