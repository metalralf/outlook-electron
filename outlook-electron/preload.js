// Runs in the Outlook page before Outlook's own code, to catch new mail for desktop notifications.
//
// Outlook on the web shows new-mail notifications through Web Push only, and Electron has no push
// service, so none would ever appear. But the server also announces each new mail over the
// connection the open page keeps ("NewMailNotification"), whichever notification style is chosen
// in Outlook's settings. Those messages are JSON whatever the transport (WebSocket, EventSource
// or a streamed fetch), so watching JSON.parse sees them all.
'use strict';

const { contextBridge, ipcRenderer } = require('electron');

contextBridge.executeInMainWorld({
  func: (report) => {
    const MARK = 'NewMailNotification';
    const parse = JSON.parse;

    const text = (v) => (typeof v === 'string' ? v : '');

    // The announcement sits a few levels down in the message: look for it by its id.
    const search = (value, depth) => {
      if (!value || typeof value !== 'object' || depth > 6) return;
      if (value.id !== MARK) {
        for (const child of Object.values(value)) search(child, depth + 1);
        return;
      }
      // Usually flat; some account types wrap the mail in Item.
      const item = value.Item;
      const itemId = item ? item.ItemId?.Id : value.ItemId;
      if (typeof itemId !== 'string') return; // connection housekeeping, not a mail
      if (item && value.EventType !== 'RowAdded') return; // an existing mail changed
      report({
        itemId,
        sender: text(item ? item.From?.Mailbox?.Name : value.Sender),
        subject: text(item ? item.Subject : value.Subject),
        preview: text(item ? item.Preview : value.PreviewText),
      });
    };

    JSON.parse = function (source, ...rest) {
      const result = parse.call(this, source, ...rest);
      try {
        if (typeof source === 'string' && source.includes(MARK)) search(result, 0);
      } catch {
        /* never get in Outlook's way */
      }
      return result;
    };
  },
  args: [(mail) => ipcRenderer.send('new-mail', mail)],
});
