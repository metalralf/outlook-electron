// Outlook Native UI. All Graph access goes through the Rust side (`graph` command): the page
// never holds a token. No framework, no build step.
"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (sel) => document.querySelector(sel);
const PAGE = 50;
const LIST_FIELDS = "id,subject,from,receivedDateTime,isRead,bodyPreview,hasAttachments";
const WELL_KNOWN = ["inbox", "drafts", "sentitems", "deleteditems", "junkemail", "archive"];

const state = {
  folders: new Map(), // id -> folder
  wellKnown: {}, // "inbox" -> id
  folderId: null,
  nextLink: null,
  messages: [],
  current: null, // the open message (full)
  search: "",
  allowImages: false,
};

// ---------------------------------------------------------------- helpers

const graph = (method, path, body = null, prefer = null) =>
  invoke("graph", { method, path, body, prefer });

const enc = encodeURIComponent;

function el(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === "class") node.className = v;
    else if (k.startsWith("on")) node.addEventListener(k.slice(2), v);
    else if (v !== false && v != null) node.setAttribute(k, v === true ? "" : v);
  }
  for (const c of children.flat()) if (c != null) node.append(c);
  return node;
}

let toastTimer;
function toast(text) {
  const t = $("#toast");
  t.textContent = text;
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (t.hidden = true), 4000);
}

function fail(err) {
  const msg = String(err);
  if (msg === "sign-in-required") return showSignIn();
  console.error(err);
  toast(msg);
}

function fmtDate(iso, long = false) {
  if (!iso) return "";
  const d = new Date(iso);
  const now = new Date();
  if (long) return d.toLocaleString(undefined, { dateStyle: "full", timeStyle: "short" });
  if (d.toDateString() === now.toDateString())
    return d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  const days = (now - d) / 864e5;
  if (days < 6) return d.toLocaleDateString(undefined, { weekday: "short" });
  return d.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    year: d.getFullYear() === now.getFullYear() ? undefined : "numeric",
  });
}

const person = (r) => r?.emailAddress?.name || r?.emailAddress?.address || "";
const personFull = (r) => {
  const { name, address } = r?.emailAddress || {};
  return name && address && name !== address ? `${name} <${address}>` : address || name || "";
};

/** "A <a@x>, b@y; c@z" -> Graph recipients. */
function parseRecipients(text) {
  return text
    .split(/[;,\n]/)
    .map((s) => s.trim())
    .filter(Boolean)
    .map((s) => {
      const m = s.match(/^(.*)<([^>]+)>$/);
      const address = (m ? m[2] : s).trim();
      const name = m ? m[1].trim().replace(/^"|"$/g, "") : undefined;
      return { emailAddress: name ? { address, name } : { address } };
    });
}

const validRecipients = (list) => list.every((r) => /^[^\s@]+@[^\s@]+$/.test(r.emailAddress.address));

const escapeHtml = (s) =>
  s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

// ---------------------------------------------------------------- theme

function setTheme(name) {
  const dark = name ? name === "dark" : matchMedia("(prefers-color-scheme: dark)").matches;
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}
let themeChoice = "";
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => setTheme(themeChoice));

// ---------------------------------------------------------------- screens

function showScreen(id) {
  for (const s of ["setup", "signin", "app"]) $("#" + s).hidden = s !== id;
}

async function showSetup(status) {
  showScreen("setup");
  $("#client-id").value = status?.client_id || "";
  $("#tenant").value = status?.tenant && status.tenant !== "organizations" ? status.tenant : "";
  $("#client-id").disabled = !!status?.from_env;
  $("#client-id").focus();
}

function showSignIn(error) {
  showScreen("signin");
  $("#signin-wait").hidden = true;
  $("#signin-btn").disabled = false;
  const box = $("#signin-error");
  box.hidden = !error;
  if (error) box.textContent = explainSignInError(String(error));
}

/** Turn Entra error codes into what the person (or their IT) has to do. */
function explainSignInError(msg) {
  const hints = [
    [/AADSTS65001|consent_required/, "The app hasn't been granted access to your mailbox yet. Accept the consent prompt, or ask IT to grant admin consent for the app registration."],
    [/AADSTS90094|AADSTS90095|AADSTS900941/, "Your organisation requires an administrator to approve this app. Ask IT to open the app registration in Entra ID, API permissions, and click \"Grant admin consent\"."],
    [/AADSTS700016/, "That application (client) ID wasn't found in your organisation. Check the ID and the tenant under \"Change app registration\"."],
    [/AADSTS50011|AADSTS500113/, "The app registration is missing the redirect URI. Add http://localhost under Authentication > Mobile and desktop applications."],
    [/AADSTS7000218|AADSTS700025|invalid_client/, "The app registration isn't set up as a public client. Turn on Authentication > Advanced settings > \"Allow public client flows\"."],
    [/AADSTS53003|AADSTS53000|AADSTS53001/, "Your organisation's Conditional Access policies blocked this sign-in (for example a compliant or managed device is required). Only IT can allow it."],
    [/AADSTS50105|AADSTS50177/, "Your account isn't assigned to this app. Ask IT to assign you (Enterprise applications > Users and groups)."],
    [/access_denied/, "Sign-in was cancelled or access was denied."],
  ];
  const hit = hints.find(([re]) => re.test(msg));
  return hit ? `${hit[1]}\n\nDetails: ${msg}` : msg;
}

async function start() {
  try {
    setTheme((themeChoice = await invoke("current_theme")));
  } catch {
    setTheme("");
  }
  const status = await invoke("status");
  if (!status.configured) return showSetup(status);
  if (!status.signed_in) return showSignIn();
  openApp(status.account);
}

async function openApp(account) {
  showScreen("app");
  $("#account-name").textContent = account || "";
  try {
    await loadFolders();
    await selectFolder(state.wellKnown.inbox || [...state.folders.keys()][0]);
  } catch (e) {
    fail(e);
  }
}

// ---------------------------------------------------------------- folders

async function loadFolders() {
  const sel = "$select=id,displayName,unreadItemCount,totalItemCount,childFolderCount,parentFolderId";
  const [top, ...wk] = await Promise.all([
    graph("GET", `/me/mailFolders?$top=200&${sel}`),
    ...WELL_KNOWN.map((name) => graph("GET", `/me/mailFolders/${name}?$select=id`).catch(() => null)),
  ]);
  WELL_KNOWN.forEach((name, i) => wk[i] && (state.wellKnown[name] = wk[i].id));
  state.folders.clear();
  for (const f of top.value) state.folders.set(f.id, f);
  // Well-known folders first in their usual order, then the rest alphabetically.
  const rank = (f) => {
    const i = WELL_KNOWN.findIndex((n) => state.wellKnown[n] === f.id);
    return i < 0 ? WELL_KNOWN.length : i;
  };
  const list = [...top.value].sort((a, b) => rank(a) - rank(b) || a.displayName.localeCompare(b.displayName));
  const ul = $("#folders");
  ul.replaceChildren(...list.map(folderNode));
  updateTitle();
}

function folderNode(f) {
  const li = el("li");
  const children = el("ul", { hidden: true });
  const twisty = el("span", { class: "twisty" }, f.childFolderCount ? "▸" : "");
  const row = el(
    "div",
    { class: "folder", "data-id": f.id, title: f.displayName },
    twisty,
    el("span", { class: "name" }, f.displayName),
    el("span", { class: "count" }, f.unreadItemCount ? String(f.unreadItemCount) : "")
  );
  twisty.addEventListener("click", async (e) => {
    e.stopPropagation();
    if (!f.childFolderCount) return;
    if (children.hidden && !children.childElementCount) {
      try {
        const sel = "$select=id,displayName,unreadItemCount,totalItemCount,childFolderCount";
        const res = await graph("GET", `/me/mailFolders/${enc(f.id)}/childFolders?$top=200&${sel}`);
        for (const c of res.value) state.folders.set(c.id, c);
        res.value.sort((a, b) => a.displayName.localeCompare(b.displayName));
        children.replaceChildren(...res.value.map(folderNode));
      } catch (err) {
        return fail(err);
      }
    }
    children.hidden = !children.hidden;
    twisty.textContent = children.hidden ? "▸" : "▾";
  });
  row.addEventListener("click", () => selectFolder(f.id));
  if (f.id === state.folderId) row.classList.add("selected");
  li.append(row, children);
  return li;
}

function setFolderCount(id, unread) {
  const f = state.folders.get(id);
  if (!f) return;
  f.unreadItemCount = Math.max(0, unread);
  const node = document.querySelector(`.folder[data-id="${CSS.escape(id)}"] .count`);
  if (node) node.textContent = f.unreadItemCount ? String(f.unreadItemCount) : "";
  updateTitle();
}

function updateTitle() {
  const inbox = state.folders.get(state.wellKnown.inbox);
  const n = inbox?.unreadItemCount || 0;
  document.title = n ? `Outlook Native (${n})` : "Outlook Native";
}

/** Fresh unread counts for the folders shown, without rebuilding the tree. */
async function refreshCounts() {
  const ids = [...document.querySelectorAll(".folder")].map((n) => n.dataset.id).slice(0, 40);
  await Promise.all(
    ids.map((id) =>
      graph("GET", `/me/mailFolders/${enc(id)}?$select=id,unreadItemCount`)
        .then((f) => setFolderCount(f.id, f.unreadItemCount))
        .catch(() => {})
    )
  );
}

// ---------------------------------------------------------------- message list

async function selectFolder(id) {
  if (!id) return;
  state.folderId = id;
  state.search = "";
  $("#search").value = "";
  for (const n of document.querySelectorAll(".folder"))
    n.classList.toggle("selected", n.dataset.id === id);
  $("#folder-title").textContent = state.folders.get(id)?.displayName || "";
  closeReader();
  await loadMessages();
}

async function loadMessages({ keepSelection = false } = {}) {
  const id = state.folderId;
  let path = `/me/mailFolders/${enc(id)}/messages?$top=${PAGE}&$select=${LIST_FIELDS}`;
  // Graph doesn't allow $orderby together with $search; search results come by relevance/date.
  path += state.search
    ? `&$search=${enc('"' + state.search.replace(/"/g, "") + '"')}`
    : "&$orderby=receivedDateTime desc";
  $("#list-status").textContent = "Loading…";
  if (!keepSelection) $("#messages").replaceChildren();
  try {
    const res = await graph("GET", path);
    if (id !== state.folderId) return; // the user moved on
    state.messages = res.value;
    state.nextLink = res["@odata.nextLink"] || null;
    renderMessages();
  } catch (e) {
    $("#list-status").textContent = "";
    fail(e);
  }
}

async function loadMore() {
  if (!state.nextLink) return;
  $("#more-btn").disabled = true;
  try {
    const res = await graph("GET", state.nextLink);
    state.messages.push(...res.value);
    state.nextLink = res["@odata.nextLink"] || null;
    renderMessages();
  } catch (e) {
    fail(e);
  } finally {
    $("#more-btn").disabled = false;
  }
}

function renderMessages() {
  const ul = $("#messages");
  const scroll = ul.scrollTop;
  ul.replaceChildren(...state.messages.map(messageNode));
  ul.scrollTop = scroll;
  $("#more-btn").hidden = !state.nextLink;
  $("#list-status").textContent = state.messages.length
    ? ""
    : state.search
      ? "Nothing found."
      : "This folder is empty.";
}

function messageNode(m) {
  const sent = [state.wellKnown.sentitems, state.wellKnown.drafts].includes(state.folderId);
  const who = sent ? (m.toRecipients || []).map(person).join(", ") || "(draft)" : person(m.from);
  const li = el(
    "li",
    { class: "msg" + (m.isRead ? "" : " unread") + (state.current?.id === m.id ? " selected" : ""), "data-id": m.id },
    el(
      "div",
      { class: "top" },
      el("span", { class: "from" }, who || "(unknown sender)"),
      el("span", { class: "date" }, fmtDate(m.receivedDateTime))
    ),
    el("div", { class: "subject" }, m.subject || "(no subject)", m.hasAttachments ? el("span", { class: "clip" }, "📎") : null),
    el("div", { class: "preview" }, (m.bodyPreview || "").slice(0, 200))
  );
  li.addEventListener("click", () => openMessage(m.id));
  return li;
}

// ---------------------------------------------------------------- reader

function closeReader() {
  state.current = null;
  $("#reader-msg").hidden = true;
  $("#reader-empty").hidden = false;
}

async function openMessage(id) {
  for (const n of document.querySelectorAll(".msg")) n.classList.toggle("selected", n.dataset.id === id);
  state.allowImages = false;
  let msg;
  try {
    msg = await graph(
      "GET",
      `/me/messages/${enc(id)}?$select=id,subject,from,toRecipients,ccRecipients,receivedDateTime,body,hasAttachments,isRead,parentFolderId`,
      null,
      'outlook.body-content-type="html"'
    );
  } catch (e) {
    return fail(e);
  }
  state.current = msg;
  $("#reader-empty").hidden = true;
  $("#reader-msg").hidden = false;
  $("#r-subject").textContent = msg.subject || "(no subject)";
  $("#r-from").textContent = personFull(msg.from);
  const to = (msg.toRecipients || []).map(personFull).join(", ");
  const cc = (msg.ccRecipients || []).map(personFull).join(", ");
  $("#r-to").textContent = (to ? `To: ${to}` : "") + (cc ? `   Cc: ${cc}` : "");
  $("#r-date").textContent = fmtDate(msg.receivedDateTime, true);
  $("#r-attachments").replaceChildren();
  msg.inline = {};
  if (msg.hasAttachments || /cid:/i.test(msg.body?.content || "")) await loadAttachments(msg);
  if (state.current !== msg) return;
  renderBody();

  if (!msg.isRead) {
    msg.isRead = true;
    const listed = state.messages.find((m) => m.id === id);
    if (listed) listed.isRead = true;
    document.querySelector(`.msg[data-id="${CSS.escape(id)}"]`)?.classList.remove("unread");
    setFolderCount(msg.parentFolderId, (state.folders.get(msg.parentFolderId)?.unreadItemCount || 1) - 1);
    graph("PATCH", `/me/messages/${enc(id)}`, { isRead: true }).catch(fail);
  }
}

async function loadAttachments(msg) {
  let list;
  try {
    list = (await graph("GET", `/me/messages/${enc(msg.id)}/attachments?$select=id,name,contentType,size,isInline`)).value;
  } catch (e) {
    return fail(e);
  }
  const html = msg.body?.content || "";
  // Inline pictures (cid:) are fetched and shown in place; everything else gets a download button.
  const inline = list.filter((a) => a.isInline && /^image\//.test(a.contentType || "") && /cid:/i.test(html));
  await Promise.all(
    inline.map(async (a) => {
      try {
        const full = await graph("GET", `/me/messages/${enc(msg.id)}/attachments/${enc(a.id)}`);
        if (full.contentId && full.contentBytes)
          msg.inline[full.contentId.replace(/^<|>$/g, "")] = `data:${a.contentType};base64,${full.contentBytes}`;
      } catch {}
    })
  );
  const files = list.filter((a) => !(a.isInline && inline.includes(a)));
  $("#r-attachments").replaceChildren(
    ...files.map((a) =>
      el(
        "li",
        {},
        el(
          "button",
          {
            title: "Save to Downloads",
            onclick: async (e) => {
              e.target.disabled = true;
              try {
                const path = await invoke("save_attachment", { messageId: msg.id, attachmentId: a.id, name: a.name || "attachment" });
                toast(`Saved to ${path}`);
              } catch (err) {
                fail(err);
              } finally {
                e.target.disabled = false;
              }
            },
          },
          `📎 ${a.name || "attachment"} (${fmtSize(a.size)})`
        )
      )
    )
  );
}

const fmtSize = (n) => (n > 1048576 ? `${(n / 1048576).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`);

/**
 * Mail HTML goes into a sandboxed frame: no scripts, no forms, no plugins, and (until the
 * person allows it) no pictures from the internet, which senders use to track opens.
 */
function renderBody() {
  const msg = state.current;
  const frame = $("#r-body");
  const isHtml = msg.body?.contentType === "html";
  let remote = false;
  let html;
  if (isHtml) {
    const doc = new DOMParser().parseFromString(msg.body.content || "", "text/html");
    doc.querySelectorAll("script, iframe, frame, frameset, object, embed, form, base, link[rel=import], meta[http-equiv]").forEach((n) => n.remove());
    for (const n of doc.querySelectorAll("*")) {
      for (const attr of [...n.attributes]) {
        if (/^on/i.test(attr.name) || /^\s*javascript:/i.test(attr.value)) n.removeAttribute(attr.name);
      }
    }
    for (const img of doc.querySelectorAll("img[src]")) {
      const src = img.getAttribute("src");
      if (/^cid:/i.test(src)) {
        const data = msg.inline[decodeURIComponent(src.slice(4))];
        if (data) img.setAttribute("src", data);
      } else if (/^https?:/i.test(src)) remote = true;
    }
    if (!remote) remote = /url\(\s*['"]?https?:|background=["']https?:/i.test(doc.documentElement.innerHTML);
    html = doc.documentElement.outerHTML;
  } else {
    html = `<html><head></head><body><pre style="white-space:pre-wrap;font:14px/1.5 system-ui,sans-serif;margin:0">${escapeHtml(msg.body?.content || "")}</pre></body></html>`;
  }
  const img = state.allowImages ? "data: https: http:" : "data:";
  const csp = `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src ${img}; style-src 'unsafe-inline' ${state.allowImages ? "https:" : ""}; font-src data:">`;
  const base = `<style>body{margin:16px 18px;font:14px/1.5 system-ui,sans-serif;overflow-wrap:anywhere}img{max-width:100%;height:auto}</style>`;
  const plainDark = !isHtml && document.documentElement.dataset.theme === "dark";
  const dark = plainDark ? `<style>body{background:#1f1f1f;color:#e6e6e6}a{color:#62abf5}</style>` : "";
  frame.classList.toggle("plain", plainDark);
  frame.srcdoc = html.replace(/<head[^>]*>/i, (h) => h + csp + base + dark);
  $("#r-images").hidden = !remote || state.allowImages;
}

// Links inside mail: web links open in the browser, mailto: opens a new message here.
$("#r-body").addEventListener("load", () => {
  const doc = $("#r-body").contentDocument;
  if (!doc) return;
  doc.addEventListener("click", (e) => {
    const a = e.target.closest?.("a[href]");
    if (!a) return;
    e.preventDefault();
    const href = a.getAttribute("href");
    if (/^mailto:/i.test(href)) {
      const u = new URL(href);
      openCompose("new", { to: decodeURIComponent(u.pathname), subject: u.searchParams.get("subject") || "" });
    } else if (/^https?:/i.test(href)) {
      invoke("open_url", { url: a.href }).catch(fail);
    }
  });
});

$("#show-images").addEventListener("click", () => {
  state.allowImages = true;
  renderBody();
});

async function messageAction(act) {
  const msg = state.current;
  if (!msg) return;
  if (["reply", "replyAll", "forward"].includes(act)) return openCompose(act, { msg });
  try {
    if (act === "unread") {
      await graph("PATCH", `/me/messages/${enc(msg.id)}`, { isRead: false });
      const listed = state.messages.find((m) => m.id === msg.id);
      if (listed) listed.isRead = false;
      setFolderCount(msg.parentFolderId, (state.folders.get(msg.parentFolderId)?.unreadItemCount || 0) + 1);
      closeReader();
      renderMessages();
    } else if (act === "delete") {
      if (msg.parentFolderId === state.wellKnown.deleteditems) {
        if (!confirm("Delete this message for good?")) return;
        await graph("DELETE", `/me/messages/${enc(msg.id)}`);
      } else {
        // Moving to Deleted Items keeps it recoverable, like Outlook does.
        await graph("POST", `/me/messages/${enc(msg.id)}/move`, { destinationId: "deleteditems" });
      }
      state.messages = state.messages.filter((m) => m.id !== msg.id);
      closeReader();
      renderMessages();
      toast("Moved to Deleted Items");
    }
  } catch (e) {
    fail(e);
  }
}

for (const b of document.querySelectorAll("[data-act]"))
  b.addEventListener("click", () => messageAction(b.dataset.act));

// ---------------------------------------------------------------- compose

let composing = null; // { mode, msg }

function openCompose(mode, { msg = null, to = "", subject = "" } = {}) {
  composing = { mode, msg };
  const titles = { new: "New message", reply: "Reply", replyAll: "Reply all", forward: "Forward" };
  $("#c-title").textContent = titles[mode] + (msg ? `: ${msg.subject || "(no subject)"}` : "");
  if (mode === "reply") to = personFull(msg.from);
  if (mode === "replyAll") {
    const me = ($("#account-name").textContent || "").toLowerCase();
    to = [msg.from, ...(msg.toRecipients || [])]
      .filter((r) => r?.emailAddress?.address?.toLowerCase() !== me)
      .map(personFull)
      .join("; ");
  }
  $("#c-to").value = to;
  $("#c-cc").value = mode === "replyAll" ? (msg.ccRecipients || []).filter((r) => r?.emailAddress?.address?.toLowerCase() !== ($("#account-name").textContent || "").toLowerCase()).map(personFull).join("; ") : "";
  $("#c-subject").value = subject;
  $("#c-subject-row").hidden = mode !== "new";
  $("#c-body").value = "";
  $("#c-note").hidden = mode === "new";
  $("#c-error").hidden = true;
  $("#c-send").disabled = false;
  $("#compose").showModal();
  (mode === "new" || mode === "forward" ? $("#c-to") : $("#c-body")).focus();
}

$("#compose-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const { mode, msg } = composing;
  const to = parseRecipients($("#c-to").value);
  const cc = parseRecipients($("#c-cc").value);
  const text = $("#c-body").value;
  const err = $("#c-error");
  err.hidden = true;
  if (!to.length) return showErr("Add at least one recipient.");
  if (!validRecipients([...to, ...cc])) return showErr("One of the addresses doesn't look right.");
  $("#c-send").disabled = true;
  try {
    if (mode === "new") {
      await graph("POST", "/me/sendMail", {
        message: {
          subject: $("#c-subject").value,
          body: { contentType: "Text", content: text },
          toRecipients: to,
          ccRecipients: cc,
        },
        saveToSentItems: true,
      });
    } else {
      // Graph adds the quoted original under the comment, the same way Outlook does.
      const comment = escapeHtml(text).replace(/\n/g, "<br>");
      const action = { reply: "reply", replyAll: "replyAll", forward: "forward" }[mode];
      await graph("POST", `/me/messages/${enc(msg.id)}/${action}`, {
        comment,
        message: { toRecipients: to, ccRecipients: cc },
      });
    }
    $("#compose").close();
    toast("Sent");
  } catch (e2) {
    showErr(String(e2) === "sign-in-required" ? "Your sign-in expired. Close this, sign in again, and send once more." : String(e2));
    $("#c-send").disabled = false;
  }
  function showErr(m) {
    err.textContent = m;
    err.hidden = false;
  }
});

$("#c-cancel").addEventListener("click", () => {
  if ($("#c-body").value.trim() && !confirm("Discard this message?")) return;
  $("#compose").close();
});

// ---------------------------------------------------------------- wiring

$("#setup-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const err = $("#setup-error");
  err.hidden = true;
  try {
    await invoke("save_config", { clientId: $("#client-id").value, tenant: $("#tenant").value });
    showSignIn();
    doSignIn();
  } catch (e2) {
    err.textContent = String(e2);
    err.hidden = false;
  }
});

async function doSignIn() {
  $("#signin-btn").disabled = true;
  $("#signin-wait").hidden = false;
  $("#signin-error").hidden = true;
  try {
    const account = await invoke("sign_in");
    openApp(account);
  } catch (e) {
    showSignIn(e);
  }
}

$("#signin-btn").addEventListener("click", doSignIn);
$("#change-app").addEventListener("click", async () => showSetup(await invoke("status")));
$("#signout-btn").addEventListener("click", async () => {
  await invoke("sign_out");
  closeReader();
  state.folders.clear();
  document.title = "Outlook Native";
  showSignIn();
});
$("#compose-btn").addEventListener("click", () => openCompose("new"));
$("#more-btn").addEventListener("click", loadMore);
$("#refresh-btn").addEventListener("click", () => {
  refreshCounts();
  loadMessages({ keepSelection: true });
});

let searchTimer;
$("#search").addEventListener("input", () => {
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => {
    state.search = $("#search").value.trim();
    closeReader();
    loadMessages();
  }, 400);
});

document.addEventListener("keydown", (e) => {
  if ($("#app").hidden || $("#compose").open) return;
  if (e.key === "F5") {
    e.preventDefault();
    $("#refresh-btn").click();
  } else if (e.key === "Delete" && state.current && document.activeElement?.tagName !== "INPUT") {
    messageAction("delete");
  } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "n") {
    e.preventDefault();
    openCompose("new");
  }
});

listen("theme", (e) => {
  themeChoice = e.payload;
  setTheme(themeChoice);
  if (state.current) renderBody();
});
listen("mail-changed", () => {
  if ($("#app").hidden) return;
  refreshCounts();
  if (state.folderId === state.wellKnown.inbox && !state.search) loadMessages({ keepSelection: true });
});
listen("signed-out", () => {
  if (!$("#app").hidden) showSignIn("Your sign-in expired. Sign in again to keep getting mail.");
});

start().catch(fail);
