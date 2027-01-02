# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Dennis Walter Godowsky
#
# RPM for Rocky Linux, RHEL and AlmaLinux 10 and newer. Builds offline:
#   rpmbuild -ta phosphor-watch-0.2.1-vendored.tar.gz

# The release profile strips the binary, so there is nothing to split off.
# A package names the computer that built it; this says none.
%global _buildhost localhost
%global debug_package %{nil}
%global app_id io.github.the_cate_tech.PhosphorWatch

Name:           phosphor-watch
Version:        0.2.1
Release:        1%{?dist}
Summary:        Play videos and music
# The app is GPL-3.0-or-later; the rest are the Rust crates and dav1d
# compiled into it. THIRD-PARTY.md lists each one.
License:        GPL-3.0-or-later AND MPL-2.0 AND BSD-2-Clause AND MIT AND Apache-2.0 AND (MIT OR Apache-2.0) AND Unicode-3.0
URL:            https://github.com/The-Cate-Tech/phosphor-watch
Source0:        %{url}/releases/download/v%{version}/%{name}-%{version}-vendored.tar.gz

ExclusiveArch:  x86_64
BuildRequires:  rust >= 1.92
BuildRequires:  cargo
BuildRequires:  gcc
BuildRequires:  make
BuildRequires:  meson
BuildRequires:  ninja-build
BuildRequires:  nasm
BuildRequires:  pkgconfig(gtk4) >= 4.16
BuildRequires:  pkgconfig(libadwaita-1) >= 1.5
BuildRequires:  pkgconfig(gstreamer-1.0) >= 1.24
BuildRequires:  pkgconfig(gstreamer-gl-1.0)
BuildRequires:  pkgconfig(gstreamer-pbutils-1.0)
BuildRequires:  gstreamer1-plugins-good
BuildRequires:  gstreamer1-plugins-bad-free
BuildRequires:  gstreamer1-plugins-ugly-free
BuildRequires:  desktop-file-utils
BuildRequires:  libappstream-glib

# All in BaseOS or AppStream: nothing here needs CRB or EPEL.
Requires:       gstreamer1-plugins-base
Requires:       gstreamer1-plugins-good
Requires:       gstreamer1-plugins-bad-free
Requires:       gstreamer1-plugins-ugly-free
# GTK stops at start without libGLESv2 but doesn't ask for it.
Requires:       libglvnd-gles
Requires:       polkit
Requires:       hicolor-icon-theme
Requires:       adwaita-icon-theme
Provides:       bundled(dav1d) = 1.5.5
# Codecs are the person's choice and never pulled in (docs/DECISIONS.md).
Suggests:       gstreamer1-plugin-libav

%description
Phosphor Watch is a simple player for the videos and music on your computer.
When a file needs a codec or driver that isn't there, it says which one in
plain words and gives the exact commands for your system, or installs the
codecs for you after showing them. It includes no patented codecs, never goes online, and keeps no list of what was
watched.

%prep
%autosetup

%build
export RUSTFLAGS="-C link-arg=-Wl,-z,relro,-z,now"
make build CARGO_FLAGS="--frozen --offline"

%install
%make_install PREFIX=%{_prefix}

%check
export RUSTFLAGS="-C link-arg=-Wl,-z,relro,-z,now"
make test CARGO_FLAGS="--frozen --offline"
%{buildroot}%{_bindir}/%{name} --version | grep -F '%{version}'
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.desktop
appstream-util validate-relax --nonet %{buildroot}%{_metainfodir}/%{app_id}.metainfo.xml

%files
%license LICENSE THIRD-PARTY.md TRADEMARKS.md third_party/dav1d-1.5.5/COPYING third_party/gst-plugin-gtk4/LICENSE-MPL-2.0
%doc README.md CHANGELOG.md SECURITY.md docs/DECISIONS.md docs/LICENSING.md docs/TESTING.md
%{_bindir}/%{name}
%dir %{_libexecdir}/%{name}
%{_libexecdir}/%{name}/install-helper
%{_datadir}/polkit-1/actions/%{app_id}.policy
%{_datadir}/applications/%{app_id}.desktop
%{_metainfodir}/%{app_id}.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/%{app_id}.*

%changelog
* Fri Jan 01 2027 Dennis Walter Godowsky <328848235+The-Cate-Tech@users.noreply.github.com> - 0.2.1-1
- Check for updates gives a real answer

* Tue Dec 29 2026 Dennis Walter Godowsky <328848235+The-Cate-Tech@users.noreply.github.com> - 0.2.0-1
- Commands for each missing codec, by system, with a picker
- Fix a crash when changing files at another speed, and codecs that stayed missing

* Sun Dec 27 2026 Dennis Walter Godowsky <328848235+The-Cate-Tech@users.noreply.github.com> - 0.1.0-1
- First release
