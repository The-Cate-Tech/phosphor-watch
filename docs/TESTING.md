# Testing

`make test` runs the unit tests and checks that the helper refuses everything but its two jobs.
After installing: `phosphor-watch --selftest`, and `phosphor-watch --probe FILE...` plays files
without a window and says what decoded them.

The unit tests include two that play generated files through the real engine: one with a
stand-in graphics decoder that always fails, and one that changes files at other speeds.

## Checked for 0.2.0, 2026-12-29

On clean containers of each system, running exactly the commands Watch shows:

| System | H.264, H.265, MPEG-4, WMV, ProRes, DTS, TrueHD, E-AC-3, ALAC |
|---|---|
| Rocky Linux 10.3 | all found, and test files play |
| Fedora 45, Debian 13, Ubuntu 24.04, Arch | decoders all found; Watch itself wasn't run there |

Also: 26 test files played 48 times over, four at once, without a failure (GStreamer stalled
twice and Watch recovered); about 1,100 random keys and clicks without a crash; the installer
signalled 12 times while dnf worked, and it finished with nothing broken.

Not run: the Intel and AMD driver commands on real cards. They were only checked for existing.

## By hand, on a real computer

- [ ] H.264 and H.265 files say "graphics card" under File details (NVIDIA)
- [ ] A 4:2:2 10-bit Lumix file plays, on the processor
- [ ] Sound comes out, and follows a change of speaker or headset
- [ ] Media keys work; the screen doesn't go dark during a film
- [ ] Full screen on each monitor: bars and pointer disappear and come back
- [ ] The password window opens when installing codecs, and closing it changes nothing
- [ ] An anamorphic clip looks right with the lens stretch set
- [ ] Shows up when searching "phosphor" in Software, and as an "Open with" choice in Files

## The update check after the change of 2026-12-30 (not released)

By Claude, in a cloud container. Dennis has not tested it.

- Tested: its unit tests for reading PackageKit's and dnf's answers pass.
- Tested with Phosphor Mic, not with Phosphor Watch: the two commands themselves, on Rocky 10.3 as an ordinary account with a signed test repository offering a newer version. `pkcon -p get-updates` reported it; `dnf -q --assumeno check-update` exited with 0 and reported nothing.
- Not tested: the button clicked in Phosphor Watch's window; opening Discover on KDE; Fedora. No RPM was built from this change.
