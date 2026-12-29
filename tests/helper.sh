#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# The install helper must refuse everything but its own two jobs.
set -uo pipefail
cd "$(dirname "$0")/.."
h=libexec/install-helper bad=0
expect() { local want=$1; shift; "$h" "$@" >/dev/null 2>&1; local got=$?
  [ "$got" = "$want" ] || { echo "FAIL: $* gave $got, not $want"; bad=1; }; }
expect 2
expect 2 firefox
expect 2 codecs extra
expect 2 --show
expect 2 --show 'codecs;id'
expect 2 --show codecs --nogpgcheck
bash -n "$h" || bad=1
if "$h" --show codecs >/dev/null 2>&1; then
  for j in codecs intel; do
    "$h" --show $j | grep -vqE '^sudo dnf -y (install (epel-release|https://(download1\.rpmfusion\.org|dl\.fedoraproject\.org)/[A-Za-z0-9._/-]+\.rpm)|--allowerasing install [a-z0-9 .-]+)$' && { echo "FAIL: odd command in $j"; bad=1; }
  done
fi
[ $bad = 0 ] && echo "helper: ok"
exit $bad
