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

## 0.2.1: the update check (2027-01-01)

By Claude, in a Rocky 10.3 container. Dennis has not tested this version.

- Tested: all 23 unit tests and the lint on Rocky 10.3.
- The check is tested against what PackageKit and dnf really said on Rocky 10.3 and Fedora 45, recorded with Phosphor Local AI 0.21.0: an update waiting, nothing waiting, the service gone, the signing key missing, the repository out of reach.
- The RPM was built without internet, then tested on a clean Rocky 10.3 (2027-01-02): the public version installed from the live repository, updated to this one through PackageKit, started, and removed. The same check code, run there as an ordinary account, said newest, then named this version when it was offered, then newest again. With PackageKit missing it said it couldn't check.
- Not tested: the button clicked in Phosphor Watch's window, on GNOME or on KDE.
