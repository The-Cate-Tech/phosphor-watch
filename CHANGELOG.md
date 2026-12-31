# Changelog

## Unreleased

- **Check for updates gives a real answer.** It asked `dnf`, which silently skips the signed Phosphor repository when an ordinary account runs it, and then said "the newest". It now asks the system's package service (PackageKit, the one behind GNOME Software and KDE Discover) first and dnf only where that isn't running, and it never calls a skipped repository "the newest". With an update waiting it opens Discover on KDE and GNOME Software elsewhere.

## 0.2.0 — 2026-12-29

First public release.

- The codec window gives the exact command for each missing codec. It detects your system, and
  a picker shows the commands for Rocky and RHEL, Fedora, Debian and Ubuntu, or Arch.
- `--check-codecs --for SYSTEM` prints them in a terminal.
- Fixed: codecs installed by hand could go on showing as missing for good.
- Fixed: a crash when opening the next file at a speed other than 1×.
- Fixed: when the graphics card couldn't decode a file, moving to the processor didn't work, and
  the film would have started over. The "use graphics card" switch had no effect on a running player.
- Fixed: closing Watch during an install could have stopped it halfway. Watch now stays open
  until it's done, and the install finishes even if Watch is killed.
- Fixed: when a file was gone, the last one kept playing under the new name.
- A file that needs two codecs now always names both.
- Turning off a subtitle file beside a film stays off for the next one. A sound track's name no
  longer replaces the film's title. Play tries again after an error.

## 0.1.0 — 2026-12-27

Not published. The first version, as an RPM for Rocky Linux and RHEL 10 and newer.

- Plays videos and music, with subtitles, sound tracks, speed, full screen and media keys.
- "Codecs and drivers" finds what's missing and installs it after showing the commands.
- AV1 plays with nothing to add.
- Remembers where long files were stopped, without storing their names.
- Stretches anamorphic footage.
