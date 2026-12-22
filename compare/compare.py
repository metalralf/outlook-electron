#!/usr/bin/env python3
"""Compares the installed outlook-electron and outlook-ladybird on this PC: startup, Speedometer 3.1,
memory and CPU. Run it with both apps closed; it takes about 10-15 minutes. Needs python and git.

    python3 compare.py [--starts N] [--iterations N] [--skip startup,idle,speedometer]

Your sign-ins: the startup and idle tests run on temporary copies of both profiles, so the real ones
are only ever read. The copies are deleted at the end. Nothing is uploaded.
Your mail: the script asks the page only whether elements such as mail rows exist, never what they say.
"""
import argparse, ctypes, functools, http.server, json, os, pathlib, queue, re, shutil, signal, socket
import statistics, subprocess, sys, tempfile, threading, time, traceback

HOME = pathlib.Path.home()
CONFIG = pathlib.Path(os.environ.get('XDG_CONFIG_HOME') or HOME / '.config')
DATA = pathlib.Path(os.environ.get('XDG_DATA_HOME') or HOME / '.local/share')
CACHE = pathlib.Path(os.environ.get('XDG_CACHE_HOME') or HOME / '.cache')

SPEEDOMETER_REPO = 'https://github.com/WebKit/Speedometer'
SPEEDOMETER_COMMIT = '1386415be8fef2f6b6bbdbe1828872471c5d802a'  # release/3.1

START_TIMEOUT = 90       # seconds to wait for the inbox
SETTLE, IDLE = 45, 30    # idle test: let Outlook finish loading, then measure for this long
STALL = 300              # Speedometer: give up after this long without a finished iteration

# Looks only at which elements are there. "mail" = a row of the message list, "screen" = Outlook's
# own layout (folder list, toolbar or message list). Returns the time on the page's own clock.
PROBE = r"""(() => {
  const find = (list) => list.find((s) => [...document.querySelectorAll(s)].slice(0, 5).some((e) => {
    const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0; })) || null;
  return JSON.stringify({ now: Date.now(), host: location.hostname,
    screen: find(['#folderPaneDroppableContainer', '#MailList', '[role="treeitem"]', '[data-app-section="NavigationPane"]']),
    mail: find(['[data-convid]', '#MailList [role="option"]', '[role="listbox"] [role="option"]']) });
})()"""

REPORT_JS = """
const post = (path, data) => fetch(path, { method: 'POST', body: JSON.stringify(data) });
const client = globalThis.benchmarkClient;
const wrap = (name, after) => {
  const original = client[name].bind(client);
  client[name] = (...args) => { const result = original(...args); after(...args); return result; };
};
wrap('didRunSuites', (values) => post('/__iteration', { score: values.score }));
wrap('didFinishLastIteration', () => post('/__done', {}));
wrap('handleError', (error) => post('/__error', { error: String(error) }));
post('/__start', { width: innerWidth, height: innerHeight });
"""


class Problem(Exception):
    """Something to tell the user in one line."""


def say(text=''):
    print(text, flush=True)


# ---------------------------------------------------------------- processes

def become_subreaper():
    # Helpers whose parent exits are handed to this script, so every process of an app stays findable.
    ctypes.CDLL(None, use_errno=True).prctl(36, 1, 0, 0, 0)


def descendants(root=None):
    children = {}
    for entry in os.listdir('/proc'):
        if entry.isdigit():
            try:
                stat = open(f'/proc/{entry}/stat').read()
            except OSError:
                continue
            fields = stat.rsplit(')', 1)[1].split()
            if fields[0] != 'Z':
                children.setdefault(int(fields[1]), []).append(int(entry))
    found, todo = [], [root or os.getpid()]
    while todo:
        for pid in children.get(todo.pop(), []):
            found.append(pid)
            todo.append(pid)
    return found


def reap():
    try:
        while os.waitpid(-1, os.WNOHANG)[0]:
            pass
    except ChildProcessError:
        pass


def cpu_seconds(pid):
    fields = open(f'/proc/{pid}/stat').read().rsplit(')', 1)[1].split()
    return (int(fields[11]) + int(fields[12])) / os.sysconf('SC_CLK_TCK')


def memory_mb(pid):
    """Proportional share: memory shared between processes is counted once in total."""
    text = open(f'/proc/{pid}/smaps_rollup').read()
    return sum(int(n) for n in re.findall(r'^(?:Pss|SwapPss):\s+(\d+)', text, re.M)) / 1024


# ---------------------------------------------------------------- talking to the page

class ElectronPage:
    """Chromium's DevTools protocol over a private pipe (no network port is opened)."""

    def __init__(self, read_fd, write_fd):
        self.read_fd, self.write_fd = read_fd, write_fd
        self.replies, self.next_id, self.session = queue.Queue(), 0, None
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        data = b''
        while True:
            try:
                chunk = os.read(self.read_fd, 65536)
            except OSError:
                return
            if not chunk:
                return
            *messages, data = (data + chunk).split(b'\0')
            for message in messages:
                message = json.loads(message)
                if 'id' in message:
                    self.replies.put(message)

    def _call(self, method, session=None, timeout=5, **params):
        self.next_id += 1
        message = {'id': self.next_id, 'method': method, 'params': params}
        if session:
            message['sessionId'] = session
        os.write(self.write_fd, json.dumps(message).encode() + b'\0')
        deadline = time.time() + timeout
        while True:
            reply = self.replies.get(timeout=max(0.01, deadline - time.time()))
            if reply['id'] == self.next_id:
                return reply.get('result', {})

    def evaluate(self, script):
        if not self.session:
            pages = [t for t in self._call('Target.getTargets').get('targetInfos', []) if t['type'] == 'page']
            if not pages:
                return None
            self.session = self._call('Target.attachToTarget', targetId=pages[0]['targetId'], flatten=True).get('sessionId')
        return self._call('Runtime.evaluate', self.session, expression=script, returnByValue=True).get('result', {}).get('value')

    def detach(self):
        # The pipe itself stays open: Chromium quits when it closes.
        if self.session:
            self._call('Target.detachFromTarget', sessionId=self.session)
            self.session = None

    def close(self):
        for fd in (self.read_fd, self.write_fd):
            os.close(fd)


class LadybirdPage:
    """Ladybird's built-in DevTools server, which speaks Firefox's remote debugging protocol."""

    def __init__(self, port):
        self.port, self.sock = port, None

    def _connect(self):
        self.sock = socket.create_connection(('127.0.0.1', self.port), 2)
        self.data, self.console = b'', None
        self._receive()  # greeting
        self._send('root', 'listTabs')
        tab = self._wait(lambda m: 'tabs' in m)['tabs'][0]['actor']
        self._send(tab, 'getWatcher', isServerTargetSwitchingEnabled=True)
        watcher = self._wait(lambda m: m.get('from') == tab and 'actor' in m)['actor']
        self._send(watcher, 'watchTargets', targetType='frame')
        self._wait(lambda m: self.console)

    def _send(self, to, kind, **more):
        data = json.dumps({'to': to, 'type': kind, **more}).encode()
        self.sock.sendall(b'%d:%s' % (len(data), data))

    def _receive(self):
        while True:
            head, colon, rest = self.data.partition(b':')
            if colon and len(rest) >= int(head):
                self.data = rest[int(head):]
                message = json.loads(rest[:int(head)])
                # A new page gets a new console.
                if message.get('type') == 'target-available-form':
                    self.console = message['target']['consoleActor']
                return message
            chunk = self.sock.recv(65536)
            if not chunk:
                raise ConnectionError('closed')
            self.data += chunk

    def _wait(self, wanted, timeout=5):
        deadline = time.time() + timeout
        while time.time() < deadline:
            self.sock.settimeout(max(0.01, deadline - time.time()))
            message = self._receive()
            if wanted(message):
                return message
        raise TimeoutError

    def evaluate(self, script):
        try:
            if not self.sock:
                self._connect()
            console = self.console
            self._send(console, 'evaluateJSAsync', text=script)
            answer = self._wait(lambda m: m.get('type') == 'evaluationResult' or self.console != console)
            return answer.get('result') if answer.get('type') == 'evaluationResult' else None
        except (OSError, LookupError, ValueError):
            self.detach()
            return None

    def detach(self):
        if self.sock:
            self.sock.close()
            self.sock = None

    close = detach


# ---------------------------------------------------------------- the two apps

class App:
    process = page = None

    def stop(self):
        """Quits the app the way the system does at logout, then makes sure all of it is gone."""
        if self.process:
            if self.page:
                try:
                    self.page.detach()
                except Exception:
                    pass
            self.process.send_signal(signal.SIGTERM) if self.process.poll() is None else None
            deadline = time.time() + 10
            while descendants() and time.time() < deadline:
                self.process.poll()
                reap()
                time.sleep(0.1)
            for pid in descendants():
                try:
                    os.kill(pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            time.sleep(0.3)
            reap()
            if self.page:
                self.page.close()
        self.process = self.page = None

    def spawn(self, args, env, **more):
        full = {**os.environ, **{k: str(v) for k, v in env.items()}}
        self.process = subprocess.Popen(args, env=full, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                        stderr=subprocess.DEVNULL, **more)


class Electron(App):
    name, command = 'Electron', 'outlook-electron'
    profile = CONFIG / 'outlook-electron'
    skip = ('Singleton*', 'lockfile', 'DevToolsActivePort')
    running = r'/usr/lib/outlook-electron'

    def files(self):
        script = pathlib.Path(shutil.which(self.command)).read_text(errors='ignore')
        found = re.search(r'exec (\S+)', script)
        self.engine = found.group(1) if found else 'electron'
        return ['/usr/lib/outlook-electron', f'/usr/lib/{self.engine}', *map(str, pathlib.Path('/usr/lib').glob('electron[0-9]*'))]

    def version(self):
        self.files()
        return f"{installed(self.command)} on {self.engine} {installed(self.engine)}"

    def start(self, profile, url=None):
        to_app, from_app = os.pipe(), os.pipe()

        def in_child():
            a, b = os.dup2(to_app[0], 60), os.dup2(from_app[1], 61)
            os.dup2(a, 3), os.dup2(b, 4)
            os.close(a), os.close(b)

        self.spawn([self.command, f'--user-data-dir={profile}', '--remote-debugging-pipe'],
                   {'OUTLOOK_URL': url} if url else {}, preexec_fn=in_child, close_fds=False)
        os.close(to_app[0]), os.close(from_app[1])
        self.page = ElectronPage(from_app[0], to_app[1])


class Ladybird(App):
    name, command = 'Ladybird', 'outlook-ladybird'
    profile = pathlib.Path(os.environ.get('OUTLOOK_PROFILE') or DATA / 'outlook-ladybird')
    skip = ('runtime',)
    running = r'ladybird'

    def files(self):
        return ['/opt/outlook-ladybird']

    def version(self):
        return installed(self.command)

    def start(self, profile, url=None):
        with socket.socket() as s:
            s.bind(('127.0.0.1', 0))
            port = s.getsockname()[1]
        env = {'OUTLOOK_PROFILE': profile, **({'OUTLOOK_URL': url} if url else {})}
        # DevTools is only needed to look for the inbox. Speedometer reports by itself.
        self.spawn([self.command, *([] if url else [f'--devtools={port}'])], env)
        self.page = LadybirdPage(port)


def installed(package):
    out = subprocess.run(['pacman', '-Q', package], capture_output=True, text=True) if shutil.which('pacman') else None
    return out.stdout.split()[-1] if out and out.returncode == 0 else '(unknown version)'


# ---------------------------------------------------------------- tests

def forget_files(*paths):
    """Drops files from the system's file cache, so the next start reads them from disk again."""
    os.sync()
    for path in paths:
        path = os.path.realpath(path)
        names = [path] if os.path.isfile(path) else [os.path.join(d, f) for d, _, fs in os.walk(path) for f in fs]
        for name in names:
            try:
                fd = os.open(name, os.O_RDONLY | os.O_NONBLOCK)
                os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)
                os.close(fd)
            except OSError:
                pass


def wait_for_inbox(app, started):
    """Seconds from launch until Outlook's screen and the first mail row, and what gave them away."""
    seen, host = {}, None
    while time.time() - started < START_TIMEOUT:
        if app.process.poll() is not None:
            raise Problem(f'{app.name} closed by itself')
        try:
            answer = app.page.evaluate(PROBE)
            state = json.loads(answer) if isinstance(answer, str) else None
        except (queue.Empty, OSError, ValueError):
            state = None
        if state:
            host = state['host']
            for what in ('screen', 'mail'):
                if state[what] and what not in seen:
                    seen[what] = (state['now'] / 1000 - started, state[what])
            if 'mail' in seen:
                break
        time.sleep(0.05)
    if not seen:
        if host and re.search(r'(^|\.)(login|microsoftonline|live)\.', host):
            raise Problem(f'{app.name} showed the sign-in page instead of the inbox')
        if host == 'chromewebdata':  # Chromium's error page
            raise Problem(f'{app.name} could not load Outlook (no connection?)')
        raise Problem(f'no inbox in {app.name} after {START_TIMEOUT} s (last page: {host})')
    return seen


def measure_start(app, profile, cold):
    if cold:
        forget_files(profile, *app.files())
    started = time.time()
    app.start(profile)
    try:
        seen = wait_for_inbox(app, started)
        time.sleep(3)  # let it save its caches, as in normal use
        return seen
    finally:
        app.stop()


def measure_idle(app, profile):
    app.start(profile)
    try:
        wait_for_inbox(app, time.time())
        app.page.detach()
        time.sleep(SETTLE)
        before, t0, memory = {p: cpu_seconds(p) for p in descendants()}, time.time(), []
        while time.time() - t0 < IDLE:
            total = 0
            for pid in descendants():
                try:
                    total += memory_mb(pid)
                except FileNotFoundError:
                    pass
                except PermissionError:
                    raise Problem(f'the system does not let me read the memory use of {app.name}')
            memory.append(total)
            time.sleep(5)
        used = 0
        for pid in descendants():
            try:
                used += cpu_seconds(pid) - before.get(pid, 0)
            except OSError:
                pass
        return {'memory': statistics.median(memory), 'cpu': 100 * used / (time.time() - t0), 'processes': len(descendants())}
    finally:
        app.stop()


class Handler(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):
        if self.path.split('?')[0] == '/__report.mjs':
            return self._answer(REPORT_JS.encode(), 'text/javascript')
        if self.path.split('?')[0] in ('/', '/index.html'):
            page = (pathlib.Path(self.directory) / 'index.html').read_text()
            main = '<script src="resources/main.mjs" type="module"></script>'
            return self._answer(page.replace(main, main + '<script src="/__report.mjs" type="module"></script>').encode(), 'text/html')
        super().do_GET()

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get('Content-Length', 0)))
        self.server.events.put((self.path[3:], json.loads(body)))
        self._answer(b'', 'text/plain')

    def _answer(self, body, kind):
        self.send_response(200)
        self.send_header('Content-Type', kind)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


def get_speedometer(folder):
    if not shutil.which('git'):
        raise Problem('git is needed to download Speedometer: sudo pacman -S git')
    run = functools.partial(subprocess.run, cwd=folder, check=True, capture_output=True)
    try:
        run(['git', 'init', '-q'])
        run(['git', 'fetch', '-q', '--depth', '1', SPEEDOMETER_REPO, SPEEDOMETER_COMMIT])
        run(['git', 'checkout', '-q', 'FETCH_HEAD'])
    except subprocess.CalledProcessError as error:
        raise Problem(f'Speedometer could not be downloaded: {error.stderr.decode().strip()[-200:]}')


def measure_speedometer(app, folder, profile, iterations):
    server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), functools.partial(Handler, directory=str(folder)))
    server.events = queue.Queue()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    scores, window, note = [], None, None
    try:
        app.start(profile, f'http://127.0.0.1:{server.server_port}/?startAutomatically&iterationCount={iterations}')
        while True:
            try:
                kind, data = server.events.get(timeout=STALL)
            except queue.Empty:
                note = f'stopped after {STALL // 60} min without progress'
                break
            if kind == 'start':
                window = f"{data['width']}x{data['height']}"
            elif kind == 'iteration':
                scores.append(data['score'])
                say(f'    {app.name}: round {len(scores)} of {iterations}, score {scores[-1]:.1f}')
            elif kind == 'error':
                note = f"stopped by an error: {data['error'][:200]}"
                break
            elif kind == 'done':
                break
    finally:
        app.stop()
        server.shutdown()
    if not scores:
        raise Problem(f'Speedometer did not finish a round in {app.name} ({note})')
    return {'score': statistics.mean(scores), 'scores': scores, 'window': window, 'note': note}


# ---------------------------------------------------------------- putting it together

def someone_running():
    names = []
    mine = os.getpid()
    for entry in os.listdir('/proc'):
        if entry.isdigit() and int(entry) != mine:
            try:
                # Chromium rewrites its command line with spaces instead of NULs.
                args = open(f'/proc/{entry}/cmdline').read().replace('\0', ' ').split()
                if os.stat(f'/proc/{entry}').st_uid != os.getuid():
                    continue
            except OSError:
                continue
            program = os.path.basename(args[0]) if args else ''
            if Electron.running in args and 'electron' in program:
                names.append('Outlook (Electron)')
            elif program.startswith('ladybird'):
                names.append('Ladybird')
    return sorted(set(names))


def copy_profile(app, to):
    if not app.profile.is_dir():
        raise Problem(f'{app.command} has no saved sign-in ({app.profile} is missing)')
    shutil.copytree(app.profile, to, symlinks=True, ignore=shutil.ignore_patterns(*app.skip))


def table(rows, names):
    rows = [('', *names, ''), *rows]
    widths = [max(len(row[i]) for row in rows) for i in range(4)]
    return '\n'.join('  '.join(cell.ljust(w) for cell, w in zip(row, widths)).rstrip() for row in rows)


def compare(a, b, better, fmt, same=0):
    """One table row: both values and who is ahead. A difference below `same` doesn't count."""
    show = lambda v: fmt.format(v) if v is not None else 'n/a'
    verdict = ''
    if a is not None and b is not None and min(a, b) > 0:
        ratio = max(a, b) / min(a, b)
        lead = 'Electron' if (a < b) == (better == 'lower') else 'Ladybird'
        verdict = 'about the same' if ratio < 1.05 or abs(a - b) < same else f'{lead} {ratio:.1f}x better'
    return show(a), show(b), verdict


def main():
    parser = argparse.ArgumentParser(description='Compare outlook-electron and outlook-ladybird on this PC.')
    parser.add_argument('--starts', type=int, default=5, help='number of warm starts per app (default 5)')
    parser.add_argument('--iterations', type=int, default=10, help='Speedometer rounds per app (default 10)')
    parser.add_argument('--skip', default='', help='comma-separated: startup, idle, speedometer')
    options = parser.parse_args()
    skip = set(options.skip.split(','))

    apps = [Electron(), Ladybird()]
    for app in apps:
        if not shutil.which(app.command):
            sys.exit(f'{app.command} is not installed.')
    if os.getuid() == 0:
        sys.exit('Run this as your normal user, without sudo.')
    if not (os.environ.get('DISPLAY') or os.environ.get('WAYLAND_DISPLAY')):
        sys.exit('Run this from a terminal on your desktop.')
    versions = [app.version() for app in apps]
    say(f'Electron: {versions[0]}\nLadybird: {versions[1]}')
    if running := someone_running():
        say(f"\nPlease quit {' and '.join(running)} (Outlook also from its tray icon). I start by myself once closed.")
        while someone_running():
            time.sleep(1)
        time.sleep(3)
    say('\nThis takes about 10-15 minutes. Windows open and close by themselves: leave the PC alone and')
    say('do not cover them. Ctrl+C stops. Your sign-ins are only copied, and the copies deleted at the end.\n')

    become_subreaper()
    CACHE.mkdir(parents=True, exist_ok=True)
    work = pathlib.Path(tempfile.mkdtemp(prefix='outlook-compare-', dir=CACHE))  # mode 700
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    signal.signal(signal.SIGHUP, lambda *_: sys.exit(1))
    results = {app.name: {'version': v} for app, v in zip(apps, versions)}
    problems = []
    awake = None

    def attempt(label, action):
        try:
            return action()
        except Problem as problem:
            problems.append(f'{label}: {problem}')
        except Exception as error:
            problems.append(f'{label}: {type(error).__name__}: {error}')
            results.setdefault('errors', []).append(traceback.format_exc())
        say(f'  ! {problems[-1]}')
        return None

    try:
        if shutil.which('systemd-inhibit'):
            awake = subprocess.Popen(['systemd-inhibit', '--what=idle:sleep', '--who=Outlook comparison', '--why=Measuring',
                                      'sleep', '7200'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            keep = awake.pid
            real = descendants
            globals()['descendants'] = lambda root=None: [p for p in real(root) if p != keep and p not in real(keep)]

        profiles = {}
        if not {'startup', 'idle'} <= skip:
            for app in apps:
                target = work / app.command
                if attempt(f'{app.name} sign-in', lambda: copy_profile(app, target) or True):
                    profiles[app.name] = target

        if 'startup' not in skip:
            say('1/3 Startup')
            failed = set()
            for number in range(3 + options.starts):
                cold = number < 3
                for app in apps:
                    if app.name not in profiles or app.name in failed:
                        continue
                    label = 'cold start' if cold else 'warm start'
                    seen = attempt(f'{app.name} {label}', lambda: measure_start(app, profiles[app.name], cold))
                    if not seen:
                        failed.add(app.name)
                        continue
                    results[app.name].setdefault('cold' if cold else 'warm', []).append(seen)
                    say(f"    {app.name} {label}: " + ', '.join(f'{what} {t:.1f} s' for what, (t, _) in seen.items()))

        if 'idle' not in skip:
            say('2/3 Memory and CPU with the inbox open')
            for app in apps:
                if app.name in profiles:
                    idle = attempt(f'{app.name} idle', lambda: measure_idle(app, profiles[app.name]))
                    if idle:
                        results[app.name]['idle'] = idle
                        say(f"    {app.name}: {idle['memory']:.0f} MB, {idle['cpu']:.1f}% CPU")

        if 'speedometer' not in skip:
            say('3/3 Speedometer 3.1 (the longest part)')
            folder = work / 'speedometer'
            folder.mkdir()
            if attempt('Speedometer', lambda: get_speedometer(folder) or True):
                for app in apps:
                    fresh = work / f'empty-{app.name}'
                    fresh.mkdir()
                    score = attempt(f'{app.name} Speedometer', lambda: measure_speedometer(app, folder, fresh, options.iterations))
                    if score:
                        results[app.name]['speedometer'] = score
                        if score['note']:
                            problems.append(f"{app.name} Speedometer: {score['note']}; score from {len(score['scores'])} rounds")
    except KeyboardInterrupt:
        problems.append('stopped early with Ctrl+C')
    finally:
        for app in apps:
            app.stop()
        if awake:
            awake.terminate()
        shutil.rmtree(work, ignore_errors=True)

    electron, ladybird = results['Electron'], results['Ladybird']

    def startup(app, kind, what):
        times = [seen[what][0] for seen in app.get(kind, []) if what in seen]
        return statistics.median(times) if times else None

    pick = lambda app, part, key: app.get(part, {}).get(key)
    rows = []
    for kind, name in (('cold', 'First start'), ('warm', 'Later starts')):
        for what, meaning in (('screen', 'Outlook appears'), ('mail', 'inbox listed')):
            rows.append((f'{name}, {meaning}', *compare(startup(electron, kind, what), startup(ladybird, kind, what), 'lower', '{:.1f} s')))
    rows.append(('Speedometer 3.1 (higher is better)', *compare(pick(electron, 'speedometer', 'score'), pick(ladybird, 'speedometer', 'score'), 'higher', '{:.1f}')))
    rows.append(('Memory, inbox open', *compare(pick(electron, 'idle', 'memory'), pick(ladybird, 'idle', 'memory'), 'lower', '{:.0f} MB')))
    rows.append(('CPU, inbox open and idle', *compare(pick(electron, 'idle', 'cpu'), pick(ladybird, 'idle', 'cpu'), 'lower', '{:.1f}%', same=1)))

    rows = [row for row in rows if row[1:3] != ('n/a', 'n/a')]

    markers = {app: sorted({sel for kind in ('cold', 'warm') for seen in results[app].get(kind, []) for _, sel in seen.values()})
               for app in ('Electron', 'Ladybird')}
    report = [f"Outlook comparison, {time.strftime('%Y-%m-%d %H:%M')}",
              f'Electron: {versions[0]}', f'Ladybird: {versions[1]}', '',
              table(rows, ('Electron', 'Ladybird')) if rows else 'No results.', '',
              'Startup: median, from launch until the page has it. First start: files read from disk again, like after a reboot.',
              'CPU: 100% = one core busy. Memory: all processes of the app, without graphics card memory.']
    windows = [results[a].get('speedometer', {}).get('window') for a in ('Electron', 'Ladybird')]
    if any(windows):
        report.append(f'Speedometer window: Electron {windows[0]}, Ladybird {windows[1]}')
    report.append(f"Inbox recognised by: {json.dumps(markers)}")
    report += ['', 'Problems:', *('- ' + p for p in problems)] if problems else []
    text = '\n'.join(report)
    say('\n' + '=' * 60 + '\n' + text + '\n' + '=' * 60)
    out = pathlib.Path.cwd() if os.access('.', os.W_OK) else HOME
    (out / 'outlook-comparison.txt').write_text(text + '\n')
    (out / 'outlook-comparison.json').write_text(json.dumps(results, indent=1))
    say(f"Saved as {out / 'outlook-comparison.txt'} (details in outlook-comparison.json)")


if __name__ == '__main__':
    main()
