#!/usr/bin/env bash
# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

# Run the real shell against isolated virtual displays. No existing desktop is used.
set -euo pipefail
cd "$(dirname "$0")/../.."
for tool in Xvfb weston cargo; do
    command -v "$tool" >/dev/null || { echo "Missing $tool" >&2; exit 1; }
done

temporary=$(mktemp -d)
xvfb_pid=
weston_pid=
cleanup() {
    for pid in "$weston_pid" "$xvfb_pid"; do
        if [[ -n "$pid" ]]; then
            kill "$pid" 2>/dev/null || true
            wait "$pid" 2>/dev/null || true
        fi
    done
    rm -rf -- "$temporary"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
mkdir -m 700 "$temporary/runtime"

wait_for() {
    local pid=$1 path=$2
    for _ in {1..100}; do
        [[ -e "$path" ]] && return 0
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 0.1
    done
    return 1
}

# -displayfd allocates an unused display number without touching the user's server.
Xvfb -displayfd 3 -screen 0 1280x720x24 -nolisten tcp -noreset -ac 3>"$temporary/display" >"$temporary/xvfb.log" 2>&1 &
xvfb_pid=$!
for _ in {1..100}; do
    [[ -s "$temporary/display" ]] && break
    kill -0 "$xvfb_pid" 2>/dev/null || break
    sleep 0.1
done
if [[ ! -s "$temporary/display" ]]; then cat "$temporary/xvfb.log" >&2; exit 1; fi
display=":$(cat "$temporary/display")"

env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET -u HAZE_INTERNAL_X11_RETRY \
    XDG_RUNTIME_DIR="$temporary/runtime" weston --backend=headless --use-pixman --no-config \
    --socket=wayland-haze-qa --idle-time=0 >"$temporary/weston.log" 2>&1 &
weston_pid=$!
if ! wait_for "$weston_pid" "$temporary/runtime/wayland-haze-qa"; then
    cat "$temporary/weston.log" >&2
    exit 1
fi

smoke=(cargo test --locked -p shell --test platform_smoke -- --nocapture)
echo 'Testing X11 presentation and cursors on Xvfb'
env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET -u HAZE_INTERNAL_X11_RETRY \
    DISPLAY="$display" XDG_RUNTIME_DIR="$temporary/runtime" HAZE_QA_BACKEND=x11 "${smoke[@]}"
echo 'Testing Wayland presentation and cursors on headless Weston'
env -u DISPLAY -u WAYLAND_SOCKET -u HAZE_INTERNAL_X11_RETRY \
    WAYLAND_DISPLAY=wayland-haze-qa XDG_RUNTIME_DIR="$temporary/runtime" HAZE_QA_BACKEND=wayland "${smoke[@]}"
echo 'Testing the X11 retry with both backends available'
env -u WAYLAND_SOCKET DISPLAY="$display" WAYLAND_DISPLAY=wayland-haze-qa \
    XDG_RUNTIME_DIR="$temporary/runtime" HAZE_INTERNAL_X11_RETRY=1 HAZE_QA_BACKEND=x11 "${smoke[@]}"
