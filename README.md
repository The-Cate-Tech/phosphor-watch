# Phosphor Watch

A simple player for the videos and music on your computer, for Rocky Linux and Red Hat
Enterprise Linux 10 and newer. When a file won't play, Watch says what's missing in plain
words and offers to fix it.

![Phosphor Watch playing a video](docs/screenshots/main.png)

## Install

```
sudo dnf install https://the-cate-tech.github.io/phosphor-packages/phosphor-repo.rpm
sudo dnf install phosphor-watch
```

Everything it needs is in Rocky's own BaseOS and AppStream repositories.

## What it does

- Plays files and folders: open them, drop them in, or double-click in your file manager
- Subtitles inside the file or beside it (`film.srt`, `film.en.srt`), several sound tracks
- Speed from ¼× to 3× with voices at their own pitch, one-picture steps, full screen
- Picks up files longer than five minutes where you stopped
- Stretches anamorphic footage (1.33× to 2×) to its proper shape
- Media keys and headset buttons
- Decodes on the graphics card when it can, and moves to the processor when the card refuses

## Codecs and drivers

Rocky and RHEL leave out H.264, H.265 and other patented formats. The **Codecs and drivers**
window opens by itself every time a file needs one that's missing. It gives the exact command
for each missing codec, and one for all of them, with a copy button. It detects your system,
and a picker switches the commands to Rocky and RHEL, Fedora, Debian and Ubuntu, or Arch. It
also checks your graphics card's driver.

![The codec window with its commands](docs/screenshots/codecs.png)

| Plays with nothing added | Needs the codec install |
|---|---|
| AV1, VP9, VP8, MPEG-2, Theora, AAC, MP3, FLAC, Opus, Vorbis, Dolby Digital | H.264, H.265, MPEG-4 (DivX, Xvid), Windows Media, ProRes, DTS, TrueHD, Dolby Digital Plus, Apple Lossless |

On Rocky, RHEL and AlmaLinux 10 there's also a button that does it for you. It shows the
exact commands and asks first; then your system asks for your password. It adds two community repositories, EPEL and RPM Fusion, which stay switched on so the
codecs get updates. It stops by itself if anything unrelated would be removed.

In a terminal, `phosphor-watch --check-codecs` prints the same, and `--for debian` (or `rocky`,
`fedora`, `arch`) prints another system's commands.

Watch itself is packaged only for Rocky, RHEL and AlmaLinux 10 so far. The other systems'
commands are there for anyone who builds it themselves, or for helping someone else.

Watch installs Intel's video driver the same way. For NVIDIA it links to Rocky's guide,
because that driver changes how the computer starts. For AMD there's nothing to install.

## Privacy

- Watch never goes online, even if a playlist file names a web address: those parts of
  GStreamer are removed from it at start. Two things you click use the network through
  other programs: installing codecs and checking for updates (both `dnf`).
- It keeps no list of what you watched. Saved positions are stored under a number instead of
  the file's name. Someone who already has a file's exact name and folder could still check
  for it. You can switch saving off, or erase it, in the menu.
- The window never runs as root. One small script does, for the two installs above:
  [`libexec/install-helper`](libexec/install-helper).

## Keys

Space plays and pauses, ← → jump 10 seconds (1 minute with Shift), ↑ ↓ volume, M mute,
F full screen, S subtitles, [ ] speed, `.` one picture forward, N P next and previous,
I file details, O open.

## Not yet

DVD and Blu-ray discs, network streams, styled (ASS) subtitles in their own fonts and
colors, and HDR shown at full brightness. See [docs/ROADMAP.md](docs/ROADMAP.md).

## Build

```
make deps
make rpm
```

## AI assistance

Claude, an AI assistant made by Anthropic, writes most of the code and documentation here, working
to Dennis Godowsky's direction. Commits with significant AI output have an `Assisted-by:` line. What
was tested and what wasn't is in [docs/TESTING.md](docs/TESTING.md).

The policy for the whole suite: [AI-POLICY.md](AI-POLICY.md).

## License

GPL-3.0-or-later, © 2026 Dennis Walter Godowsky. The name and icon are covered by
[TRADEMARKS.md](TRADEMARKS.md). Other people's work inside it: [THIRD-PARTY.md](THIRD-PARTY.md).
Watch is its own program, built on GStreamer. It contains no VLC code and isn't connected
to VideoLAN, apart from using their free AV1 decoder, dav1d.
