# Comparing the Electron and Ladybird versions

`compare.py` measures the installed `outlook-electron` and `outlook-ladybird` side by side: startup
(until Outlook appears and until the inbox is listed), Speedometer 3.1, and memory and CPU with the
inbox open. Quit both apps, then run:

```bash
curl -fsSL https://raw.githubusercontent.com/metalralf/outlook-tauri/claude/project-thread-vemcfw/compare/compare.py | python3 -
```

It needs `python` and `git`, takes 10-15 minutes and saves `outlook-comparison.txt`.

- **Sign-ins:** startup and idle run on temporary copies of both profiles, deleted afterwards. The real ones are only read.
- **Mail:** the script asks the page whether mail rows exist, never what they say. Nothing is uploaded.
- **How it sees the inbox:** Chromium's DevTools pipe in Electron, Ladybird's own DevTools server (local, only during those tests) in Ladybird. Same check, same clock.
- **First start** drops the apps' files from the disk cache first. That approximates a start after a reboot.
- **Speedometer** is served from this PC (WebKit's `release/3.1`, fixed commit), with an empty profile in the installed apps.
