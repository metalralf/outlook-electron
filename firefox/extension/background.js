// Outlook for Linux helper. Runs only in the private Outlook profile that the launcher creates.
// - Pages outside Outlook / Microsoft sign-in (links in emails etc.) open in the default browser
//   through the native helper, instead of as tabs in the app window.
// - Starting the app again brings the existing window forward (the launcher opens FOCUS_HOST).

const HOST = "outlook_firefox";
const FOCUS_HOST = "focus.outlook-firefox.invalid";

// Same list as the Tauri app: Outlook itself, Microsoft sign-in and Microsoft's CDNs.
const INTERNAL_SUFFIXES = [
  "outlook.office.com",
  "outlook.office365.com",
  "outlook.live.com",
  "outlook.cloud.microsoft",
  "office.com",
  "office.net",
  "office365.com",
  "microsoftonline.com",
  "microsoft.com",
  "live.com",
  "msauth.net",
  "msftauth.net",
  "msauthimages.net",
  "msidentity.com",
  "cloud.microsoft",
  "static.microsoft",
];

// OUTLOOK_EXTRA_HOSTS, read from the launcher's environment by the native helper.
let extraHosts = [];
const ready = browser.runtime
  .sendNativeMessage(HOST, { config: true })
  .then((reply) => {
    extraHosts = (reply?.extraHosts ?? []).map((h) => h.toLowerCase());
  })
  .catch((e) => console.warn("native helper unavailable:", e));

function isInternal(url) {
  if (["about:", "blob:", "data:", "moz-extension:"].includes(url.protocol)) return true;
  if (url.protocol !== "https:") return false;
  const host = url.hostname.toLowerCase();
  const matches = (s) => host === s || host.endsWith("." + s);
  return INTERNAL_SUFFIXES.some(matches) || extraHosts.some(matches);
}

async function openExternal(url) {
  if (!["http:", "https:", "mailto:"].includes(url.protocol)) return;
  try {
    await browser.runtime.sendNativeMessage(HOST, { open: url.href });
  } catch (e) {
    // No native helper: fall back to a normal tab (the window style then shows a tab bar).
    await browser.tabs.create({ url: url.href });
  }
}

// The tab that holds Outlook: the first tab of the first normal window.
async function outlookTab() {
  const tabs = await browser.tabs.query({ windowType: "normal" });
  return tabs.find((t) => t.url && t.url.startsWith("https:") && isInternal(new URL(t.url))) ?? tabs[0];
}

async function focusOutlook(exceptTabId) {
  const tab = await outlookTab();
  if (!tab || tab.id === exceptTabId) return;
  await browser.tabs.update(tab.id, { active: true });
  await browser.windows.update(tab.windowId, { focused: true, drawAttention: true });
}

// A tab that exists only for the link being redirected away (new, blank history) is closed.
async function closeIfOnlyForThis(tabId) {
  if (tabId < 0) return;
  try {
    const tab = await browser.tabs.get(tabId);
    const all = await browser.tabs.query({});
    if (all.length > 1 && (!tab.url || tab.url === "about:blank")) {
      await browser.tabs.remove(tabId);
    }
  } catch {
    // Tab already gone.
  }
}

browser.webRequest.onBeforeRequest.addListener(
  async (details) => {
    await ready;
    const url = new URL(details.url);
    if (url.hostname === FOCUS_HOST) {
      await closeIfOnlyForThis(details.tabId);
      await focusOutlook(details.tabId);
      return { cancel: true };
    }
    if (isInternal(url)) return {};
    await openExternal(url);
    await closeIfOnlyForThis(details.tabId);
    return { cancel: true };
  },
  { urls: ["<all_urls>"], types: ["main_frame"] },
  ["blocking"]
);
