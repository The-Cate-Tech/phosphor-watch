# SPDX-License-Identifier: GPL-3.0-or-later
#   make deps      install what the build needs (Rocky, RHEL, Fedora; asks first)
#   make test      unit tests, and playing generated files where ffmpeg exists
#   make rpm       the RPM, into dist/
# Installing without the RPM isn't supported: the password step needs the
# helper and its polkit rule in their system places.
PREFIX ?= /usr
CARGO_FLAGS ?= --locked
ID := io.github.the_cate_tech.PhosphorWatch
WITH := bash build-aux/dav1d.sh run
.PHONY: build test check deps tarballs rpm install licenses

build:
	$(WITH) cargo build --release $(CARGO_FLAGS)

test:
	$(WITH) cargo test --release $(CARGO_FLAGS)
	bash tests/helper.sh

check: test

deps:
	bash build-aux/setup-build-deps.sh

licenses:
	bash build-aux/gen-third-party.sh

tarballs:
	bash build-aux/make-tarballs.sh

rpm: tarballs
	rpmbuild -ta --define "_topdir $(CURDIR)/dist/rpmbuild" dist/phosphor-watch-*-vendored.tar.gz
	cp dist/rpmbuild/RPMS/x86_64/phosphor-watch-*.rpm dist/rpmbuild/SRPMS/phosphor-watch-*.src.rpm dist/

install:
	install -Dm755 target/release/phosphor-watch $(DESTDIR)$(PREFIX)/bin/phosphor-watch
	install -Dm755 libexec/install-helper $(DESTDIR)$(PREFIX)/libexec/phosphor-watch/install-helper
	install -Dm644 data/$(ID).policy $(DESTDIR)$(PREFIX)/share/polkit-1/actions/$(ID).policy
	install -Dm644 data/$(ID).desktop $(DESTDIR)$(PREFIX)/share/applications/$(ID).desktop
	install -Dm644 data/$(ID).metainfo.xml $(DESTDIR)$(PREFIX)/share/metainfo/$(ID).metainfo.xml
	mkdir -p $(DESTDIR)$(PREFIX)/share/icons
	cp -r data/icons/hicolor $(DESTDIR)$(PREFIX)/share/icons/
