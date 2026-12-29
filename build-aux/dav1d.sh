#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Dennis Walter Godowsky
# dav1d, the AV1 decoder, built into Watch: Rocky's own repositories have no
# AV1 player support at all, and EPEL can't be required.
#   build-aux/dav1d.sh fetch           download and check the source
#   build-aux/dav1d.sh build           compile it (static) into target/dav1d
#   build-aux/dav1d.sh run COMMAND...  build if needed, then run COMMAND with it
set -euo pipefail
cd "$(dirname "$0")/.."
v=1.5.5
sum=ca96b1d0ba3f01f55de7231d775892b64994ba061aaeeaaa4f662a390b3abf9e
src=third_party/dav1d-$v out=$PWD/target/dav1d
fetch() {
  [ -f "$src/meson.build" ] && return
  mkdir -p target
  curl -fsSL -o target/dav1d.tar.xz "https://downloads.videolan.org/pub/videolan/dav1d/$v/dav1d-$v.tar.xz"
  echo "$sum  target/dav1d.tar.xz" | sha256sum -c --quiet
  tar xf target/dav1d.tar.xz -C third_party
}
build() {
  [ -f "$out/lib/libdav1d.a" ] && return
  fetch
  meson setup target/dav1d-build "$src" --prefix="$out" --libdir=lib --buildtype=release \
    --default-library=static -Denable_tools=false -Denable_tests=false
  ninja -C target/dav1d-build install
}
case "${1:-}" in
  fetch) fetch ;;
  build) build ;;
  run) shift; build
    export PKG_CONFIG_PATH="$out/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}" SYSTEM_DEPS_DAV1D_LINK=static
    exec "$@" ;;
  *) sed -n '4,9p' "$0"; exit 2 ;;
esac
