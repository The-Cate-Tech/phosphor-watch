// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Talks to libexec/install-helper, and asks dnf about updates. This file
//! never builds a command that runs as root: the helper has a fixed list.

use gtk::gio::{self, prelude::*};
use gtk::glib;
use std::ffi::OsStr;

/// Fixed when the package is built; not a setting anyone can change.
pub const HELPER: &str = match option_env!("PHOSPHOR_WATCH_HELPER") {
    Some(p) => p,
    None => "/usr/libexec/phosphor-watch/install-helper",
};

/// Is this RPM package here? Only used to leave out steps already done.
pub fn have_rpm(name: &str) -> bool {
    std::process::Command::new("rpm").args(["-q", "--quiet", name]).status().is_ok_and(|s| s.success())
}

/// Fits the commands to this computer: no sources it already has, and whoever
/// has the ffmpeg command keeps it when the libraries under it are swapped.
pub fn fit(cmds: Vec<String>) -> Vec<String> {
    let keep = have_rpm("ffmpeg-free");
    let done = |c: &str| {
        ["epel-release", "rpmfusion-free-release", "rpmfusion-nonfree-release"].iter().any(|p| c.contains(p) && have_rpm(p))
    };
    let whole = |c: String| if keep && c.ends_with(" ffmpeg-libs") { c + " ffmpeg" } else { c };
    cmds.into_iter().filter(|c| !done(c)).map(whole).collect()
}

/// What a job would run, or why this system can't.
pub fn commands(job: &str) -> Result<Vec<String>, String> {
    let o = std::process::Command::new(HELPER)
        .args(["--show", job])
        .output()
        .map_err(|_| "Watch's install helper is missing. Reinstall phosphor-watch.".to_string())?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).lines().map(String::from).collect())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
    }
}

thread_local! {
    static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// An install is going on. One at a time, and Watch stays open for it.
pub fn busy() -> bool {
    BUSY.get()
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The password window was closed.
    Cancelled,
    Failed(&'static str),
}

fn code(p: &gio::Subprocess) -> Option<i32> {
    p.has_exited().then(|| p.exit_status())
}

/// Asks for the password (polkit does that, not Watch) and runs one job,
/// handing over each line of output as it comes.
pub async fn run(job: &str, line: impl Fn(&str)) -> Outcome {
    BUSY.set(true);
    let o = run_job(job, line).await;
    BUSY.set(false);
    o
}

async fn run_job(job: &str, line: impl Fn(&str)) -> Outcome {
    let args = [OsStr::new("/usr/bin/pkexec"), OsStr::new(HELPER), OsStr::new(job)];
    let Ok(p) = gio::Subprocess::newv(&args, gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_MERGE) else {
        return Outcome::Failed("pkexec couldn't be started. Copy the commands into a terminal instead.");
    };
    if let Some(out) = p.stdout_pipe() {
        let read = gio::DataInputStream::new(&out);
        loop {
            match read.read_line_utf8_future(glib::Priority::DEFAULT).await {
                Ok(Some(l)) => line(&l),
                Ok(None) => break,
                // A name that isn't UTF-8 only costs that one line.
                Err(e) if e.matches(glib::ConvertError::IllegalSequence) => {}
                Err(_) => break,
            }
        }
    }
    let _ = p.wait_future().await;
    match code(&p) {
        Some(0) => Outcome::Done,
        Some(126) => Outcome::Cancelled,
        Some(127) => Outcome::Failed("The password wasn't accepted, or no password window could open. Nothing was changed."),
        Some(4) => Outcome::Failed("Stopped before removing anything that isn't related. The list is below."),
        _ => Outcome::Failed("One of the commands failed. Its message is below."),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Update {
    Newest,
    Ready(String),
}

/// PackageKit's answer. It is the service behind GNOME Software and KDE Discover and holds the
/// repository's key, so an ordinary account gets a real answer from it (the suite's rule:
/// SOFTWARE-MANAGERS.md in The-Cate-Tech/phosphor-packages). `pkcon -p get-updates` exits with 5
/// when nothing is waiting and lists "Kind  name-version-release.arch (repository)" otherwise.
/// `None`: it couldn't be asked, so dnf gets the question.
pub fn read_packagekit(code: Option<i32>, out: &str) -> Option<Update> {
    match code {
        Some(5) => Some(Update::Newest),
        Some(0) => Some(
            out.split_whitespace()
                .find_map(|t| {
                    let v = t.strip_prefix("phosphor-watch-")?;
                    if !v.starts_with(|c: char| c.is_ascii_digit()) {
                        return None;
                    }
                    let v = v.rsplit(':').next().unwrap_or(v);
                    Some(Update::Ready(v.split('-').next().unwrap_or(v).to_string()))
                })
                .unwrap_or(Update::Newest),
        ),
        _ => None,
    }
}

/// dnf run by an ordinary account skips a signed repository whose key isn't in that account's
/// cache, and still exits with 0. That must never read as "the newest".
pub fn dnf_skipped(err: &str) -> bool {
    err.contains("GPG") || err.contains("Ignoring repositories")
}

/// The software manager's updates page: Discover on KDE, GNOME Software elsewhere, whichever
/// of the two is installed.
pub fn open_software() -> bool {
    let gnome: (&str, &[&str]) = ("gnome-software", &["--mode=updates"]);
    let kde: (&str, &[&str]) = ("plasma-discover", &["--mode", "update"]);
    let on_kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("KDE"));
    let order = if on_kde { [kde, gnome] } else { [gnome, kde] };
    order.iter().any(|(app, args)| std::process::Command::new(app).args(*args).spawn().is_ok())
}

/// Asks the system's package service, then dnf, only when clicked. Installs nothing.
pub async fn check_update() -> Result<Update, String> {
    let pk = [OsStr::new("pkcon"), OsStr::new("-p"), OsStr::new("get-updates")];
    let launcher = gio::SubprocessLauncher::new(gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE);
    launcher.setenv("LC_ALL", "C", true);
    if let Ok(p) = launcher.spawn(&pk) {
        if let Ok((out, _)) = p.communicate_utf8_future(None).await {
            if let Some(u) = read_packagekit(code(&p), &out.unwrap_or_default()) {
                return Ok(u);
            }
        }
    }
    let mut last = String::new();
    for only in [&["--disablerepo=*", "--enablerepo=phosphor"][..], &[]] {
        let mut a: Vec<&OsStr> = ["dnf", "-q", "--assumeno", "check-update", "--refresh"].iter().map(OsStr::new).collect();
        a.extend(only.iter().map(OsStr::new));
        a.push(OsStr::new("phosphor-watch"));
        let p = gio::Subprocess::newv(&a, gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE)
            .map_err(|_| "dnf isn't on this system".to_string())?;
        let (out, err) = p.communicate_utf8_future(None).await.map_err(|e| e.to_string())?;
        let err = err.map(|e| e.to_string());
        if err.as_deref().is_some_and(dnf_skipped) {
            return Err("couldn\u{2019}t check from this account. Your software app shows any update".into());
        }
        match code(&p) {
            Some(0) => return Ok(Update::Newest),
            Some(100) => return Ok(Update::Ready(version_in(&out.unwrap_or_default()))),
            _ => last = err.unwrap_or_default().trim().lines().last().unwrap_or("dnf stopped").to_string(),
        }
    }
    Err(last)
}

/// "phosphor-watch.x86_64  1:0.2.0-1.el10  phosphor" gives "0.2.0".
fn version_in(out: &str) -> String {
    out.lines()
        .find(|l| l.starts_with("phosphor-watch."))
        .and_then(|l| l.split_whitespace().nth(1))
        .map(|v| v.rsplit(':').next().unwrap_or(v).split('-').next().unwrap_or(v).to_string())
        .unwrap_or_else(|| "a newer version".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packagekits_answers_are_understood() {
        assert_eq!(read_packagekit(Some(5), "There are no updates available at this time.\n"), Some(Update::Newest));
        assert_eq!(
            read_packagekit(Some(0), "Results:\nAvailable    phosphor-watch-1:0.9.1-1.el10.x86_64 (phosphor)\n"),
            Some(Update::Ready("0.9.1".into()))
        );
        assert_eq!(read_packagekit(Some(0), "Security bash-5.2-1.el10.x86_64 (baseos)\n"), Some(Update::Newest));
        assert_eq!(read_packagekit(Some(7), ""), None);
    }
    #[test]
    fn a_repository_dnf_skipped_is_never_the_newest() {
        assert!(dnf_skipped("Importing GPG key 0xA53D7305:\n"));
        assert!(!dnf_skipped(""));
    }
    #[test]
    fn reads_dnfs_answer() {
        assert_eq!(version_in("\nphosphor-watch.x86_64   0.2.0-1.el10   phosphor\n"), "0.2.0");
        assert_eq!(version_in("phosphor-watch.x86_64 1:0.3.1-2.el10 phosphor"), "0.3.1");
        assert_eq!(version_in(""), "a newer version");
    }
}
