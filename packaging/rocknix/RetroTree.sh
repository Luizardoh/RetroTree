#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
. /etc/profile

app=/storage/.config/retrotree/retrotree
cache=/storage/.config/retrotree/cache

if [ ! -x "$app" ]; then
    echo "RetroTree executable not found: $app" >&2
    exit 1
fi
mkdir -p "$cache" || exit 1

# ROCKNIX exposes set_kill through /etc/profile. Clear its marker on exit.
if type set_kill >/dev/null 2>&1; then
    set_kill set retrotree
    trap 'set_kill stop' EXIT
fi
# SDL chooses the system video driver and controller database from the profile.
# Use SDL's desktop fullscreen instead of assuming a sway_fullscreen signature.
export RETROTREE_FULLSCREEN=1
"$app" --scan-root /roms --cache-dir "$cache"
