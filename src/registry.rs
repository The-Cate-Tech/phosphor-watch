// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! GStreamer remembers what each plugin can do and looks again only when the
//! plugin's own file changes. The codec install often changes only the FFmpeg
//! library underneath, so GStreamer would go on saying "missing" for good.
//! Watch keeps its own copy of that list, thrown away whenever the system's
//! library folders or graphics driver change (docs/DECISIONS.md, 19).

use std::hash::{Hash, Hasher};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

const WATCHED: [&str; 8] = [
    "/usr/lib64",
    "/usr/lib/x86_64-linux-gnu",
    "/usr/lib",
    "/usr/lib64/gstreamer-1.0",
    "/usr/lib64/dri",
    "/usr/lib/x86_64-linux-gnu/dri",
    "/usr/lib/dri",
    "/dev/dri",
];

fn state(folders: &[&str]) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    crate::VERSION.hash(&mut h);
    for f in folders {
        // Adding, replacing or removing a file changes its folder's time.
        std::fs::metadata(f).ok().map(|m| (m.ino(), m.mtime(), m.mtime_nsec())).hash(&mut h);
    }
    std::fs::read("/proc/driver/nvidia/version").ok().hash(&mut h);
    h.finish()
}

fn pick(dir: &Path, folders: &[&str]) -> PathBuf {
    let want = format!("registry-{:016x}.bin", state(folders));
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name();
        let n = n.to_string_lossy();
        if n.starts_with("registry-") && n != want.as_str() {
            let _ = std::fs::remove_file(e.path());
        }
    }
    dir.join(want)
}

/// First thing in `main`, while there is only one thread.
pub fn use_own() {
    let dir = gtk::glib::user_cache_dir().join("phosphor-watch");
    // Someone's own choice stands, unless it's ours from before a restart.
    if std::env::var_os("GST_REGISTRY").is_some_and(|p| !Path::new(&p).starts_with(&dir)) {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    std::env::set_var("GST_REGISTRY", pick(&dir, &WATCHED));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_new_library_means_a_new_list() {
        let (libs, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let watched = [libs.path().to_str().unwrap()];
        let a = pick(cache.path(), &watched);
        assert_eq!(a, pick(cache.path(), &watched));
        std::fs::write(&a, "old").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(libs.path().join("libavcodec.so.61"), "x").unwrap();
        assert_ne!(a, pick(cache.path(), &watched));
        assert!(!a.exists(), "the old list is thrown away");
    }
}
