#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -e
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
. /etc/profile
manager="$here/retrotree-manager/retrotree-manager"
if [ ! -x "$manager" ]; then
    echo "RetroTree Manager executable not found: $manager" >&2
    exit 1
fi
if type set_kill >/dev/null 2>&1; then
    set_kill set retrotree-manager
    trap 'set_kill stop' EXIT
fi
"$manager"
