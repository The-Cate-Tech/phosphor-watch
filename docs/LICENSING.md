# Licensing

Watch is GPL-3.0-or-later, © 2026 Dennis Walter Godowsky.

| What | How it's used | License |
|---|---|---|
| Rust crates | compiled in | listed one by one in THIRD-PARTY.md |
| gst-plugin-gtk4 (patched, `third_party/`) | compiled in | MPL-2.0 |
| dav1d 1.5.5 | compiled in, unmodified | BSD-2-Clause |
| GTK 4, libadwaita, GLib | linked, from the system | LGPL-2.1-or-later |
| GStreamer and its plugins | linked or loaded, from the system | LGPL-2.1-or-later; some plugins in "ugly-free" are GPL-2.0-or-later |
| dnf, pkexec | run as separate programs | GPL-2.0-or-later, LGPL-2.0-or-later |
| Inter | the word in the icon, as shapes | OFL-1.1 |

**Never included:** H.264, H.265, ProRes, DTS, TrueHD or any other patented decoder, and nothing
of NVIDIA's or Intel's. The person installs those from RPM Fusion and EPEL, if they choose to.
This file explains choices; it isn't legal advice.
