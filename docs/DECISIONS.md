# Decisions

1. **GStreamer, not VLC's or mpv's engine.** GStreamer is the only one in Rocky and RHEL's own
   repositories. libVLC and libmpv are in EPEL, which an RPM here can't require. It also
   reports exactly which decoder a file needs, which is what the codec window is built on.
2. **Rust and GTK 4 with libadwaita**, like the rest of the suite. Tokens from Phosphor Mic.
3. **Watch installs codecs itself** (Dennis, 2026-12-27). This differs from Phosphor Film,
   which only shows commands. It always shows the commands first, and the system asks for the
   password.
4. **The helper takes one word.** `install-helper` accepts `codecs` or `intel` and nothing else.
   Each has its own polkit action, asks every time, and works only for the person at the
   screen. The window can't pass it a package, an address or an option.
5. **`ffmpeg-libs` with `--allowerasing`.** Tested on Rocky 10.3, 2026-12-27. The smaller add-on
   `libavcodec-freeworld` needs no replacing, but it refuses to install whenever EPEL's
   FFmpeg is older than RPM Fusion's, which was the case that day. Because `--allowerasing` can
   remove things, the helper does a dry run and stops if anything but EPEL's "-free" FFmpeg
   packages would go.
6. **RPM Fusion from download1.rpmfusion.org.** `mirrors.rpmfusion.org` redirects to a mirror
   that could be anyone's. That first package isn't signature-checked by dnf, so it comes
   straight from the project over https. Everything after it is checked against its key.
7. **NVIDIA's driver is a link, never a button.** It's a kernel driver and Secure Boot may need
   steps before Linux starts. Same rule as Film (D50). Phosphor Drivers will do this properly.
8. **dav1d is built in.** AV1 is free to use, but Rocky 10 has no GStreamer decoder for it, and
   neither EPEL nor RPM Fusion had one for EL10. BSD-2-Clause, linked statically.
9. **No network.** Every GStreamer element that can open a web address is removed from the
   process at start. A unit test checks http, https, rtsp, rtmp, udp and ftp.
10. **Positions without names.** Keys are a 64-bit hash of the path. That stops casual reading,
    not someone testing a path they already know; the README says so. No recent files list.
11. **One file doesn't run on to the next.** Opening one file brings its folder along for the
    next and previous buttons. Only a folder or several files play through.
12. **Icon:** a black film projector with two reels, "Watch" in green. No cone, no clapperboard
    (Film's), no screen (Show's).
13. **RPM only for now** (Dennis, 2026-12-27: "RPM and Rocky/RHEL 10+ is the target").
14. **No Phosphor command bus in 0.1.** Simple first; on the roadmap.
15. **Subtitle files are read and drawn by Watch, not GStreamer.** playbin3's `suburi` adds the text
    after the film has started loading, and in testing on Rocky 10.3 a film then sometimes never
    started. Subtitles inside the file still go through GStreamer.
16. **The `ffmpeg` command survives the swap.** If EPEL's `ffmpeg-free` is installed, the full
    `ffmpeg` is installed in its place, because Phosphor Convert and others run it.
17. **Built-in subtitles always load; the overlay hides them.** Turning a track off just after
    playbin3 had turned it on stalled starts: rarely on an idle computer, about one time in three
    for one test file on a busy one. Turning it on later through the "text" flag did nothing.
    So Watch leaves GStreamer's choice alone and uses `subtitleoverlay`'s "silent" switch, which
    is instant. Tracks are only changed when a person picks another one in a playing file.
18. **A stalled load is started again.** After 17, GStreamer 1.26.7 itself still stopped halfway
    through a start about once in 600, on a test computer running four players at once. The cause
    is inside decodebin3. Watch restarts a load when the tracks are known but nothing is ready
    after 4 seconds, up to three times, then says so. A disk that's still spinning up doesn't
    count, because its tracks aren't known yet.
19. **Watch keeps its own copy of GStreamer's plugin list.** GStreamer looks again only when a
    plugin's own file changes. Replacing the FFmpeg library under `gstreamer1-plugin-libav`
    changes no plugin, so H.264 stayed "missing" for good (Rocky 10.3 and Fedora 45). Watch's
    copy is named after the state of the library folders and rebuilt when they change.
20. **Changing which decoder comes first also takes it out of the registry and puts it back.** A running
    player renews its own list of decoders only when the registry gains or loses one. A
    changed rank alone did nothing until Watch was restarted.
21. **A new `scaletempo` for every file.** In GStreamer 1.26.7, stopping it frees its buffer but
    keeps the count of what was in there. The next file with other sound settings then crashed.
22. **Commands for four systems, a button for one.** (Dennis, 2026-12-29: a command for each codec, by
    detected system, with a picker.) The button stays on Rocky, RHEL and AlmaLinux 10, where the
    whole install was tested. Copied commands are joined with `&&`, so a failed one stops the rest.
    They leave out `-y`: whoever types them answers for themselves.
23. **AMD on Fedora uses `--best`.** RPM Fusion's freeworld driver sometimes lags behind Fedora's
    graphics packages; without `--best` dnf would quietly step six of them back.
24. **Nothing may interrupt the installer.** It ignores hang-up and stop signals and goes on reading
    dnf's output after Watch is gone, because half a transaction is worse than an unwanted one.

## Check for updates asks PackageKit first (2026-12-30)

The suite's rule since 2026-12-30; the evidence and the options that were turned down are in SOFTWARE-MANAGERS.md in The-Cate-Tech/phosphor-packages. Found with Phosphor Mic on Rocky 10.3: `dnf check-update` run by an ordinary account skips a signed repository (the key isn't in that account's dnf cache and `--assumeno` declines it) and still exits with 0, so the button said "the newest" with an update waiting. PackageKit, the service behind GNOME Software and KDE Discover, holds the key and answers correctly for any account, whichever repository the package came from. So: `pkcon -p get-updates` first; dnf only where that can't be asked, and a repository dnf skipped is reported as "couldn't check". Never `-y`, never a key accepted, nothing installed, no forced refresh (it can ask for a password). The answer is as fresh as PackageKit's cache. To install, the button opens Discover on KDE and GNOME Software elsewhere. Known gap: Fedora Workstation 44 and later, where GNOME Software no longer uses PackageKit; nothing was tested on Fedora.

## Check for updates reads the words, not the exit code (2027-01-01)

The suite's rule as first written believed PackageKit's exit code. Phosphor Local AI 0.21.0 measured both programs on Rocky 10.3 and Fedora 45: `pkcon` ends with 0 when its service is gone, and with 5 both for "no updates" and for a repository it couldn't read; `dnf -q` doesn't print "Ignoring repositories"; dnf 5 marks trouble with `>>>` and names no repository. So the words are read too, `-q` is gone, and anything that isn't a clear answer is "couldn't check". The recorded answers are in the tests.
