"""Drives Ladybird through its own WebDriver server to see how far Outlook's sign-in gets.

Usage: python3 -I webdriver-run.py WEBDRIVER_PORT OUTPUT_DIR

Records the URL and title over time, screenshots, and whether the Microsoft sign-in form
takes an e-mail address and moves on (a made-up address, so it stops at "account not found").
"""
import base64, json, sys, time, urllib.request

port, out = sys.argv[1], sys.argv[2]
base = f"http://127.0.0.1:{port}"
report = []


def log(*parts):
    line = " ".join(str(p) for p in parts)
    print(line, flush=True)
    report.append(line)


def call(method, path, body=None, timeout=120):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(base + path, data=data, method=method,
                                 headers={"Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return json.load(r).get("value")
    except urllib.error.HTTPError as e:
        return {"error": e.code, "body": e.read().decode(errors="replace")[:500]}
    except Exception as e:  # timeouts, refused connections
        return {"error": repr(e)}


def shot(sid, name):
    v = call("GET", f"/session/{sid}/screenshot")
    if isinstance(v, str):
        with open(f"{out}/wd-{name}.png", "wb") as f:
            f.write(base64.b64decode(v))
    else:
        log("screenshot failed:", v)


def js(sid, script):
    return call("POST", f"/session/{sid}/execute/sync", {"script": script, "args": []})


for _ in range(30):
    status = call("GET", "/status", timeout=5)
    if isinstance(status, dict) and "error" not in status:
        break
    time.sleep(1)

s = call("POST", "/session", {"capabilities": {"alwaysMatch": {"timeouts": {"pageLoad": 90000}}}})
if not isinstance(s, dict) or "sessionId" not in s:
    log("could not start a session:", s)
    sys.exit(0)
sid = s["sessionId"]
log("session", sid, "browser", s.get("capabilities", {}).get("browserVersion"))
call("POST", f"/session/{sid}/window/rect", {"width": 1280, "height": 800})

t0 = time.time()
log("navigate:", call("POST", f"/session/{sid}/url", {"url": "https://outlook.office.com/mail/"}, timeout=150))
log(f"navigate returned after {time.time() - t0:.1f}s")
for i in range(8):
    log(f"t+{time.time() - t0:5.1f}s url={call('GET', f'/session/{sid}/url')!r} title={call('GET', f'/session/{sid}/title')!r}")
    time.sleep(5)
shot(sid, "1-signin")
log("userAgent:", js(sid, "return navigator.userAgent"))
log("page facts:", js(sid, """return {
  readyState: document.readyState,
  elements: document.getElementsByTagName('*').length,
  emailInput: !!document.querySelector('input[type=email], input[name=loginfmt]'),
  text: (document.body ? document.body.innerText : '').slice(0, 400)
}"""))

email = call("POST", f"/session/{sid}/element",
             {"using": "css selector", "value": "input[type=email], input[name=loginfmt]"})
if isinstance(email, dict) and len(email) == 1 and "error" not in email:
    eid = list(email.values())[0]
    log("type e-mail:", call("POST", f"/session/{sid}/element/{eid}/value",
                             {"text": "nobody@example.com"}))
    shot(sid, "2-typed")
    nxt = call("POST", f"/session/{sid}/element",
               {"using": "css selector", "value": "#idSIButton9, input[type=submit], button[type=submit]"})
    if isinstance(nxt, dict) and len(nxt) == 1 and "error" not in nxt:
        log("click Next:", call("POST", f"/session/{sid}/element/{list(nxt.values())[0]}/click", {}))
        time.sleep(8)
        shot(sid, "3-after-next")
        log("after Next:", js(sid, "return (document.body ? document.body.innerText : '').slice(0, 400)"))
    else:
        log("no Next button:", nxt)
else:
    log("no e-mail field:", email)

call("DELETE", f"/session/{sid}")
with open(f"{out}/webdriver-report.txt", "w") as f:
    f.write("\n".join(report) + "\n")
