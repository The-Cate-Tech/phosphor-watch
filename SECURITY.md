# Security

Please report security problems privately: open the
[Security tab](https://github.com/The-Cate-Tech/phosphor-watch/security) and choose **Report a
vulnerability**. If that button isn't there, open an issue that only asks for a private contact.

The parts worth looking at first are `libexec/install-helper`, the only thing that runs as root,
and `src/formats.rs` (`stay_offline`). Media files are decoded by GStreamer, FFmpeg and dav1d,
so keep the system updated. dav1d is built into Watch: a security fix in it needs a new Watch.

Only the newest release gets fixes.
