#!/usr/bin/env bash
# Runs Ladybird's normal window under Xvfb pointed at Outlook and screenshots the screen over
# a minute, keeping Ladybird's log (with every JavaScript exception) beside the pictures.
# Usage: gui-run.sh LADYBIRD_BINARY OUTPUT_DIR LABEL [extra ladybird args...]
set -uo pipefail
bin=$1 out=$2 label=$3
shift 3
mkdir -p "$out"
profile=$(mktemp -d)
url=${OUTLOOK_URL:-https://outlook.office.com/mail/}

start() {
    "$bin" --profile-path "$profile" --log-all-js-exceptions "$@" "$url" \
        >"$out/$label.log" 2>&1 &
    pid=$!
}

start "$@"
sleep 6
if ! kill -0 "$pid" 2>/dev/null; then
    echo "$label: Ladybird exited at once; retrying with --disable-sandbox" | tee -a "$out/$label.notes"
    start --disable-sandbox "$@"
fi

t=0
for at in 5 15 30 45 60 90; do
    sleep $((at - t)); t=$at
    if ! kill -0 "$pid" 2>/dev/null; then
        echo "$label: Ladybird exited before ${at}s" | tee -a "$out/$label.notes"
        break
    fi
    import -display "$DISPLAY" -window root "$out/$label-${at}s.png" 2>/dev/null || true
done
kill "$pid" 2>/dev/null; sleep 2; kill -9 "$pid" 2>/dev/null
grep -ci 'exception\|error' "$out/$label.log" | sed "s/^/$label: log lines mentioning exception or error: /" | tee -a "$out/$label.notes"
true
