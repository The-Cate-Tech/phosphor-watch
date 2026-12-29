#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Dennis Walter Godowsky
# Into dist/, from the committed tree:
#   phosphor-watch-<v>.tar.gz            the source
#   phosphor-watch-<v>-vendored.tar.gz   with every crate and dav1d inside;
#                                        "rpmbuild -ta" builds it offline
set -euo pipefail
cd "$(dirname "$0")/.."
v="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
n="phosphor-watch-$v"
mkdir -p dist
rm -rf "dist/$n" "dist/$n.tar.gz" "dist/$n-vendored.tar.gz"
git archive --format=tar.gz --prefix="$n/" -o "dist/$n.tar.gz" HEAD
git archive --format=tar --prefix="$n/" HEAD | tar -x -C dist
( cd "dist/$n"
  bash build-aux/dav1d.sh fetch
  rm -rf target
  mkdir -p .cargo
  cargo vendor --locked --versioned-dirs vendor > .cargo/config.toml )
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$(git log -1 --format=%ct)" \
    -C dist -czf "dist/$n-vendored.tar.gz" "$n"
rm -rf "dist/$n"
