// Outlook for Linux (Firefox edition): settings for the private Outlook profile.
// Rewritten on every start by the launcher; edit the copy in the package, not the profile.

// Window: no browser toolbars (see chrome/userChrome.css), normal system title bar.
user_pref("toolkit.legacyUserProfileCustomizations.stylesheets", true);
user_pref("browser.tabs.inTitlebar", 0);
user_pref("browser.toolbars.bookmarks.visibility", "never");
user_pref("sidebar.revamp", false);
user_pref("sidebar.verticalTabs", false);

// Start straight into Outlook (the launcher appends browser.startup.homepage), no first-run pages.
user_pref("browser.startup.page", 1);
user_pref("browser.aboutwelcome.enabled", false);
user_pref("browser.startup.homepage_override.mstone", "ignore");
user_pref("startup.homepage_welcome_url", "");
user_pref("startup.homepage_welcome_url.additional", "");
user_pref("browser.shell.checkDefaultBrowser", false);
// Firefox's welcome / Terms of Use dialog: shown once by your normal Firefox profile already,
// so it isn't shown again in this app's private profile.
user_pref("termsofuse.bypassNotification", true);
user_pref("datareporting.policy.dataSubmissionPolicyBypassNotification", true);
user_pref("browser.newtabpage.enabled", false);
user_pref("browser.newtabpage.activity-stream.showSponsored", false);
user_pref("browser.newtabpage.activity-stream.showSponsoredTopSites", false);
user_pref("browser.urlbar.suggest.quicksuggest.sponsored", false);
user_pref("browser.tabs.warnOnClose", false);
user_pref("browser.tabs.closeWindowWithLastTab", true);
user_pref("browser.sessionstore.resume_from_crash", false);
user_pref("browser.uitour.enabled", false);
user_pref("browser.messaging-system.whatsNewPanel.enabled", false);
user_pref("extensions.pocket.enabled", false);
user_pref("browser.translations.automaticallyPopup", false);
user_pref("browser.ml.chat.enabled", false);
user_pref("browser.taskbarTabs.enabled", false);
user_pref("identity.fxaccounts.enabled", false);

// Load the helper extension that the launcher puts in the profile, without asking.
// (Firefox still requires it to be signed by Mozilla.)
user_pref("extensions.autoDisableScopes", 0);
user_pref("extensions.enabledScopes", 5);
user_pref("extensions.startupScanScopes", 1);

// Outlook's own pop-outs ("Open in new window") stay real windows; other links open as tabs
// (or, with the helper extension, in your default browser).
user_pref("browser.link.open_newwindow", 3);
user_pref("browser.link.open_newwindow.restriction", 2);

// Speed: Firefox's defaults are already right (WebRender GPU compositing, VA-API video), so
// nothing is forced here; forcing them on unsupported drivers causes glitches.

// This profile only talks to Outlook: no telemetry, studies or crash report prompts.
user_pref("datareporting.healthreport.uploadEnabled", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("toolkit.telemetry.enabled", false);
user_pref("toolkit.telemetry.unified", false);
user_pref("app.shield.optoutstudies.enabled", false);
user_pref("app.normandy.enabled", false);
user_pref("browser.crashReports.unsubmittedCheck.autoSubmit2", false);
