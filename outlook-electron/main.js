// Outlook desktop: Outlook on the web in an Electron window. On Arch it runs on the system's
// shared Electron; on Windows, macOS and other Linux distros it ships with its own.
'use strict';

const { app, BrowserWindow, Menu, Notification, Tray, ipcMain, nativeImage, nativeTheme, session, shell } = require('electron');
const { spawn, execFile } = require('node:child_process');
const path = require('node:path');

app.setName('outlook-electron');
// Windows shows notifications only for an app ID that matches the installer's shortcut.
if (process.platform === 'win32') app.setAppUserModelId('dev.local.outlook-electron');

/** Work/school accounts. Override with OUTLOOK_URL, e.g. https://outlook.live.com/mail/ for personal accounts. */
const START_URL = process.env.OUTLOOK_URL || 'https://outlook.office.com/mail/';

/**
 * Domains that stay inside the app: Outlook itself, Microsoft sign-in, and Microsoft's CDNs.
 * Everything else (links in emails, etc.) opens in the default browser.
 * Add your company's own sign-in domain (ADFS, Okta, ...) with OUTLOOK_EXTRA_HOSTS=sso.example.com,...
 */
const INTERNAL_SUFFIXES = [
  'outlook.office.com',
  'outlook.office365.com',
  'outlook.live.com',
  'outlook.cloud.microsoft',
  'office.com',
  'office.net',
  'office365.com',
  'microsoftonline.com',
  'microsoft.com',
  'live.com',
  'msauth.net',
  'msftauth.net',
  'msauthimages.net',
  'msidentity.com',
  'cloud.microsoft',
  'static.microsoft',
  ...(process.env.OUTLOOK_EXTRA_HOSTS || '')
    .split(',')
    .map((h) => h.trim().toLowerCase())
    .filter(Boolean),
];

const ICON = nativeImage.createFromPath(path.join(__dirname, 'icon.png'));

function hostIsInternal(host) {
  host = host.toLowerCase().replace(/^\./, '');
  return INTERNAL_SUFFIXES.some((s) => host === s || host.endsWith('.' + s));
}

function isInternal(url) {
  let u;
  try {
    u = new URL(url);
  } catch {
    return false;
  }
  // Data, blob and about: pages are part of the page itself.
  if (['about:', 'blob:', 'data:'].includes(u.protocol)) return true;
  return u.protocol === 'https:' && hostIsInternal(u.hostname);
}

function openExternal(url) {
  // Only hand ordinary links and mail addresses to the desktop.
  try {
    if (['http:', 'https:', 'mailto:'].includes(new URL(url).protocol)) shell.openExternal(url);
  } catch {
    /* not a URL */
  }
}

// Microsoft checks the browser: present plain Chrome, without Electron's and the app's own tokens.
app.userAgentFallback =
  process.env.OUTLOOK_USER_AGENT ||
  app.userAgentFallback
    .replace(/ Electron\/\S+/, '')
    .replace(/(\(KHTML, like Gecko\))(?: \S+)*? (Chrome\/)/, '$1 $2');

let mainWindow = null;
let tray = null;
let quitting = false;

function showMain() {
  if (!mainWindow) return;
  if (mainWindow.isMinimized()) mainWindow.restore();
  mainWindow.show();
  mainWindow.focus();
}

function toggleMain() {
  if (mainWindow && mainWindow.isVisible()) mainWindow.hide();
  else showMain();
}

/** Opens Chromium's own graphics report (is GPU rendering actually on?) in a separate window. */
let gpuWindow = null;
function openGpuInfo() {
  if (gpuWindow) return gpuWindow.show();
  gpuWindow = new BrowserWindow({ width: 900, height: 700, title: 'Outlook for Linux: graphics info', icon: ICON });
  gpuWindow.setMenu(null);
  gpuWindow.on('closed', () => (gpuWindow = null));
  gpuWindow.loadURL('chrome://gpu');
}

/** Allow notifications (new mail, reminders) and harmless page features; deny everything else. */
const ALLOWED_PERMISSIONS = new Set(['notifications', 'clipboard-sanitized-write', 'fullscreen']);

function setUpSession(ses) {
  ses.setPermissionRequestHandler((_wc, permission, callback) => callback(ALLOWED_PERMISSIONS.has(permission)));
  ses.setPermissionCheckHandler((_wc, permission) => ALLOWED_PERMISSIONS.has(permission));
  keepSessionCookies(ses);
}

/**
 * Stay signed in across restarts: Chromium forgets cookies without an expiry date ("session
 * cookies") when the app quits. Store the ones Microsoft sets with an expiry, like a browser that
 * restores the last session does.
 */
const SESSION_COOKIE_DAYS = 30;
function keepSessionCookies(ses) {
  ses.cookies.on('changed', (_event, cookie, _cause, removed) => {
    if (removed || !cookie.session || !cookie.domain || !hostIsInternal(cookie.domain)) return;
    const hostOnly = cookie.hostOnly ?? !cookie.domain.startsWith('.');
    const details = {
      url: `https://${cookie.domain.replace(/^\./, '')}${cookie.path || '/'}`,
      name: cookie.name,
      value: cookie.value,
      path: cookie.path,
      secure: cookie.secure,
      httpOnly: cookie.httpOnly,
      sameSite: cookie.sameSite,
      expirationDate: Date.now() / 1000 + SESSION_COOKIE_DAYS * 86400,
    };
    if (!hostOnly) details.domain = cookie.domain;
    ses.cookies.set(details).catch(() => {});
  });
}

function createMainWindow() {
  mainWindow = new BrowserWindow({
    width: 1280,
    height: 860,
    minWidth: 800,
    minHeight: 560,
    title: 'Outlook',
    icon: ICON,
    autoHideMenuBar: true,
    webPreferences: {
      contextIsolation: true,
      sandbox: true,
      nodeIntegration: false,
      spellcheck: true,
      preload: path.join(__dirname, 'preload.js'),
    },
  });
  mainWindow.setMenu(null);

  const wc = mainWindow.webContents;

  // target=_blank links (most links inside emails) and pop-outs.
  // Keep everything in one window: internal pop-outs ("open in new window") simply don't open.
  wc.setWindowOpenHandler(({ url }) => {
    if (!isInternal(url)) openExternal(url);
    return { action: 'deny' };
  });

  // Links that would leave Outlook/Microsoft sign-in go to the default browser.
  const guard = (event, url) => {
    url = event.url || url;
    if (!isInternal(url)) {
      event.preventDefault();
      openExternal(url);
    }
  };
  wc.on('will-navigate', guard);
  // Top-level redirects too (add your company SSO with OUTLOOK_EXTRA_HOSTS if it gets sent out).
  wc.on('will-redirect', (event, url) => {
    if (event.isMainFrame !== false) guard(event, url);
  });

  // Closing the window hides it to the tray so new-mail notifications keep coming.
  mainWindow.on('close', (event) => {
    if (!quitting) {
      event.preventDefault();
      mainWindow.hide();
    }
  });

  mainWindow.loadURL(START_URL);
}

/** New mail caught by preload.js: show it as a desktop notification that opens the window. */
const announced = new Set(); // Outlook can hear about the same mail more than once
const openNotifications = new Set(); // keeps them from being garbage-collected, which loses the click

function notifyNewMail(event, mail) {
  if (!mainWindow || event.sender !== mainWindow.webContents || !isInternal(event.senderFrame?.url)) return;
  if (announced.has(mail.itemId)) return;
  announced.add(mail.itemId);
  if (announced.size > 500) announced.delete(announced.values().next().value);
  // Looking at Outlook already: the mail just appeared in the list.
  if (mainWindow.isFocused()) return;

  let body = [mail.subject, mail.preview].filter(Boolean).join('\n').slice(0, 300);
  // Linux desktops may read the text as HTML-like markup; mail text must not be able to use that.
  if (process.platform === 'linux') body = body.replace(/</g, '‹').replace(/>/g, '›');

  const notification = new Notification({
    title: mail.sender || 'New mail',
    body,
    icon: ICON,
  });
  openNotifications.add(notification);
  if (openNotifications.size > 50) openNotifications.delete(openNotifications.values().next().value);
  const done = () => openNotifications.delete(notification);
  notification.on('click', () => {
    done();
    showMain();
  });
  notification.on('close', done);
  notification.on('failed', (_event, error) => {
    done();
    console.error('Notification failed:', error);
  });
  notification.show();
}

function createTray() {
  const size = process.platform === 'darwin' ? 18 : 32;
  tray = new Tray(ICON.resize({ width: size, height: size }));
  tray.setToolTip('Outlook');
  tray.setContextMenu(
    Menu.buildFromTemplate([
      { label: 'Show / Hide Outlook', click: toggleMain },
      { label: 'Reload', click: () => mainWindow && mainWindow.webContents.reload() },
      { label: 'Graphics info', click: openGpuInfo },
      { type: 'separator' },
      { label: 'Quit', click: () => app.quit() },
    ]),
  );
  // Desktops that do report clicks on the icon itself (some do): toggle the window.
  tray.on('click', toggleMain);
}

/**
 * Light/dark: follow the desktop's colour preference (the freedesktop portal setting that GNOME,
 * KDE and others publish) and keep following it when it changes. nativeTheme.themeSource sets
 * CSS `prefers-color-scheme`, which Outlook uses when its theme is set to follow the system.
 * OUTLOOK_THEME=light / dark forces one. Uses gdbus (from glib2, which Electron already needs).
 */
const PORTAL_ARGS = [
  '--dest', 'org.freedesktop.portal.Desktop',
  '--object-path', '/org/freedesktop/portal/desktop',
];

function portalValueToTheme(text) {
  // gdbus prints e.g. "(<<uint32 1>>,)" or "(<uint32 1>,)": 1 = prefer dark, 2 = prefer light.
  const m = /uint32 (\d)/.exec(text);
  if (!m) return null;
  return { 1: 'dark', 2: 'light' }[m[1]] || 'system';
}

function applyTheme(theme) {
  if (theme) nativeTheme.themeSource = theme;
}

function followColorScheme() {
  const forced = process.env.OUTLOOK_THEME;
  if (forced === 'dark' || forced === 'light') return applyTheme(forced);
  // Windows and macOS: Electron follows the system setting by itself.
  if (process.platform !== 'linux') return;

  const read = (method, next) =>
    execFile(
      'gdbus',
      ['call', '--session', ...PORTAL_ARGS, '--method', `org.freedesktop.portal.Settings.${method}`,
        'org.freedesktop.appearance', 'color-scheme'],
      { timeout: 2000 },
      (err, stdout) => (err ? next && next() : applyTheme(portalValueToTheme(stdout))),
    );
  // ReadOne (newer portals), then the deprecated Read. Without a portal Chromium's own GTK
  // theme detection is left in charge.
  read('ReadOne', () => read('Read'));

  // Live changes.
  const monitor = spawn('gdbus', ['monitor', '--session', ...PORTAL_ARGS], { stdio: ['ignore', 'pipe', 'ignore'] });
  monitor.on('error', () => {});
  let buffered = '';
  monitor.stdout.on('data', (chunk) => {
    buffered += chunk;
    const lines = buffered.split('\n');
    buffered = lines.pop();
    for (const line of lines) {
      if (line.includes('SettingChanged') && line.includes("'org.freedesktop.appearance'") && line.includes("'color-scheme'")) {
        applyTheme(portalValueToTheme(line));
      }
    }
  });
  app.on('will-quit', () => monitor.kill());
}

// Launching it again just brings the existing window forward.
if (!app.requestSingleInstanceLock()) {
  app.quit();
} else {
  app.on('second-instance', showMain);
  // macOS: clicking the Dock icon brings the hidden window back.
  app.on('activate', showMain);
  app.on('before-quit', () => (quitting = true));
  // The window hides instead of closing, so the app lives on in the tray.
  app.on('window-all-closed', () => {});

  app.whenReady().then(() => {
    setUpSession(session.defaultSession);
    ipcMain.on('new-mail', notifyNewMail);
    followColorScheme();
    createMainWindow();
    createTray();
  });
}
