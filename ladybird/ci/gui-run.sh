#!/usr/bin/env bash
# Runs Ladybird's normal window under Xvfb pointed at Outlook and screenshots the screen over
# 90 seconds, keeping Ladybird's log (with every JavaScript exception) beside the pictures.
# Window titles go to the job log, and each screenshot is also printed there as a base64 JPEG
# between "--- jpeg NAME ---" lines, so it can be read without downloading the artifact.
# With TYPE_EMAIL set, types that address into Microsoft's sign-in form after 30 seconds and
# presses Enter, to see whether the form works (use an address with no password to give).
# Usage: [NO_URL=1] [TYPE_EMAIL=address] gui-run.sh OUTPUT_DIR LABEL COMMAND [ARGS...]
set -uo pipefail
out=$1 label=$2
shift 2
mkdir -p "$out"
url=${OUTLOOK_URL:-https://outlook.office.com/mail/}

# NO_URL=1 when COMMAND opens Outlook by itself (the installed launcher).
[[ -n ${NO_URL:-} ]] || set -- "$@" "$url"
"$@" >"$out/$label.log" 2>&1 &
pid=$!

t=0
for at in 5 15 30 45 60 90; do
    sleep $((at - t)); t=$at
    if ! kill -0 "$pid" 2>/dev/null; then
        echo "$label: Ladybird exited before ${at}s" | tee -a "$out/$label.notes"
        break
    fi
    titles=$(xdotool search --onlyvisible --name . getwindowname %@ 2>/dev/null | paste -sd'|')
    echo "$label ${at}s: windows: ${titles:-none}" | tee -a "$out/$label.notes"
    import -display "$DISPLAY" -window root "$out/$label-${at}s.png" 2>/dev/null || continue
    if [[ $at == 30 && -n ${TYPE_EMAIL:-} ]]; then
        win=$(xdotool search --onlyvisible --name . | head -1)
        xdotool windowactivate --sync "$win" 2>/dev/null || xdotool windowfocus --sync "$win"
        xdotool type --delay 60 "$TYPE_EMAIL" && xdotool key Return
        echo "$label ${at}s: typed $TYPE_EMAIL and pressed Enter" | tee -a "$out/$label.notes"
    fi
    if [[ $at == 30 || $at == 60 || $at == 90 ]]; then
        echo "--- jpeg $label-${at}s ---"
        convert "$out/$label-${at}s.png" -resize 960x -quality 55 jpg:- | base64 -w0; echo
        echo "--- end ---"
    fi
done
kill "$pid" 2>/dev/null; sleep 2; kill -9 "$pid" 2>/dev/null
grep -v '^Fontconfig warning' "$out/$label.log" | tail -40 | sed "s/^/$label log: /"
true
