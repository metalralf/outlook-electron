#!/usr/bin/env python3
"""Does the saved start page make outlook-electron start faster with your real mailbox, and where does
the time go? Starts it with the saved page on and off in turn. Takes about 5 minutes.

Your sign-in is only copied, and the copies are deleted at the end. Nothing is uploaded. The script
asks the page for element presence, timings, and the names of Outlook's own requests, never for mail.
"""
import json, os, pathlib, queue, shutil, signal, statistics, sys, tempfile, time, types, urllib.request

# The process handling and inbox detection come from compare.py, pinned to one commit.
COMPARE = 'https://raw.githubusercontent.com/metalralf/outlook-tauri/9ccdc013c28ada2f081aad499f8633d6abe5ef1b/compare/compare.py'
ROUNDS = int(os.environ.get('ROUNDS', 8))
MODES = {'off': '0', 'on': '1'}

DETAILS = r"""(() => {
  const n = performance.getEntriesByType('navigation')[0], res = performance.getEntriesByType('resource');
  const js = res.filter((r) => /\/owamail\/.*\.js/.test(r.name));
  const own = res.filter((r) => /^(fetch|xmlhttprequest)$/.test(r.initiatorType) && new URL(r.name).host === location.host);
  const label = (r) => { const u = new URL(r.name);
    return ((u.searchParams.get('action') || '').match(/^[A-Za-z]+$/) || u.pathname.match(/[A-Za-z.]+$/) || ['other'])[0]; };
  return JSON.stringify({ origin: performance.timeOrigin, now: Date.now(), document: n.responseEnd,
    paint: (performance.getEntriesByName('first-contentful-paint')[0] || {}).startTime,
    scripts: js.length, lastScript: Math.max(0, ...js.map((r) => r.responseEnd)),
    version: (document.querySelector('meta[name=scriptVer]') || {}).content,
    requests: own.map((r) => [label(r), Math.round(r.startTime), Math.round(r.duration)]).slice(0, 40) });
})()"""


def load_compare():
    module = types.ModuleType('compare')
    exec(compile(urllib.request.urlopen(COMPARE, timeout=30).read(), 'compare.py', 'exec'), module.__dict__)
    return module


def start(C, app, profile, mode):
    """One start: seconds until the inbox, the pages passed on the way, and the page's own timings."""
    os.environ['OUTLOOK_SAVED_PAGE'] = MODES[mode]
    started = time.time()
    app.start(profile)
    pages, enabled = [], False
    try:
        while time.time() - started < C.START_TIMEOUT:
            if app.process.poll() is not None:
                raise C.Problem('Outlook closed by itself')
            try:
                state = json.loads(app.page.evaluate(C.PROBE) or 'null')
                if state and not enabled:
                    app.page._call('Performance.enable', app.page.session)
                    enabled = True
            except (queue.Empty, OSError, ValueError, TypeError):
                state = None
            if state and state['host']:
                if not pages or pages[-1][0] != state['host']:
                    pages.append((state['host'], round(state['now'] / 1000 - started, 2)))
                if state['mail']:
                    seen = state['now'] / 1000 - started
                    d = json.loads(app.page.evaluate(DETAILS))
                    work = {m['name']: m['value'] for m in app.page._call('Performance.getMetrics', app.page.session).get('metrics', [])}
                    begin = d['origin'] / 1000 - started
                    result = {'inbox': seen, 'begin': begin, 'document': begin + d['document'] / 1000,
                              'paint': begin + d['paint'] / 1000 if d.get('paint') else None,
                              'lastScript': begin + d['lastScript'] / 1000, 'scripts': d['scripts'],
                              'script': work.get('ScriptDuration'), 'busy': work.get('TaskDuration'),
                              'version': d.get('version'), 'pages': pages,
                              'requests': [(n, round(begin + s / 1000, 2), ms) for n, s, ms in d['requests']]}
                    time.sleep(3)  # let it save its caches, as in normal use
                    return result
            time.sleep(0.03)
        raise C.Problem(f'no inbox after {C.START_TIMEOUT} s (last page: {pages[-1][0] if pages else "none"})')
    finally:
        app.stop()


def prime(C, app, profile, mode):
    """Runs the app until its caches are filled and, in 'on' mode, the start page is saved."""
    os.environ['OUTLOOK_SAVED_PAGE'] = MODES[mode]
    app.start(profile)
    try:
        C.wait_for_inbox(app, time.time())
        app.page.detach()
        deadline = time.time() + 60
        time.sleep(22)
        while mode == 'on' and not saved(profile) and time.time() < deadline:
            time.sleep(1)
    finally:
        app.stop()


def saved(profile):
    return (profile / 'start-page.json').exists()


def main(C):
    if C.someone_running():
        C.say('Please quit Outlook, also from its tray icon. I start by myself once it is closed.')
        while C.someone_running():
            time.sleep(1)
        time.sleep(3)
    app = C.Electron()
    C.say(f'outlook-electron {app.version()}\nAbout 5 minutes. Windows open and close by themselves: leave the PC alone.\n')
    C.become_subreaper()
    C.CACHE.mkdir(parents=True, exist_ok=True)
    work = pathlib.Path(tempfile.mkdtemp(prefix='outlook-start-', dir=C.CACHE))
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    runs, notes = {m: [] for m in MODES}, []
    try:
        for mode in MODES:
            C.say(f'Preparing: saved page {mode}')
            C.copy_profile(app, work / mode)
            prime(C, app, work / mode, mode)
        if not saved(work / 'on'):
            raise C.Problem('the app did not save a start page (is it version 0.6.0?)')
        for number in range(ROUNDS):
            for mode in (list(MODES) if number % 2 else list(MODES)[::-1]):
                had = saved(work / mode)
                run = start(C, app, work / mode, mode)
                runs[mode].append(run)
                C.say(f"  round {number + 1}, saved page {mode}: inbox {run['inbox']:.2f} s, Outlook {run['version']}")
                if mode == 'on' and had and not saved(work / mode):
                    notes.append(f'round {number + 1}: Outlook rejected the saved page and it was deleted')
                elif mode == 'on' and not had:
                    notes.append(f'round {number + 1}: no saved page was there to use')
    except C.Problem as problem:
        notes.append(str(problem))
    except KeyboardInterrupt:
        notes.append('stopped early')
    finally:
        app.stop()
        shutil.rmtree(work, ignore_errors=True)
    report(C, runs, notes, app)


def report(C, runs, notes, app):
    def median(mode, key):
        values = [r[key] for r in runs[mode] if r[key] is not None]
        return f'{statistics.median(values):.2f}' if values else 'n/a'
    lines = ['=' * 60, f"Start test, outlook-electron {app.version()}", '',
             f"{'seconds after launch (median)':34}{'page off':>10}{'page on':>10}"]
    for key, name in (('begin', 'last page load begins'), ('document', 'start page received'), ('paint', 'first content'),
                      ('lastScript', 'last script loaded'), ('inbox', 'inbox listed'),
                      ('script', 'time spent running scripts'), ('busy', 'time the page was busy')):
        lines.append(f"{name:34}{median('off', key):>10}{median('on', key):>10}")
    for mode, results in runs.items():
        if results:
            typical = sorted(results, key=lambda r: r['inbox'])[len(results) // 2]
            lines += ['', f'Saved page {mode}, all inbox times: ' + ' '.join(f"{r['inbox']:.2f}" for r in results),
                      '  Outlook versions: ' + ' '.join(sorted({str(r['version']) for r in results})),
                      '  pages passed: ' + ', '.join(f'{h} at {t}' for h, t in typical['pages']) + f"; {typical['scripts']} scripts",
                      '  requests (start, ms): ' + ', '.join(f'{n} {s} {ms}' for n, s, ms in typical['requests'])]
    lines += ['', *('Note: ' + n for n in notes), '=' * 60]
    C.say('\n'.join(lines))


if __name__ == '__main__':
    main(load_compare())
