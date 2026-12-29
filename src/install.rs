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

/// Asks only the Phosphor repository, only when clicked. Installs nothing.
pub async fn check_update() -> Result<Update, String> {
    let mut last = String::new();
    for only in [&["--disablerepo=*", "--enablerepo=phosphor"][..], &[]] {
        let mut a: Vec<&OsStr> = ["dnf", "-q", "--assumeno", "check-update", "--refresh"].iter().map(OsStr::new).collect();
        a.extend(only.iter().map(OsStr::new));
        a.push(OsStr::new("phosphor-watch"));
        let p = gio::Subprocess::newv(&a, gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE)
            .map_err(|_| "dnf isn't on this system".to_string())?;
        let (out, err) = p.communicate_utf8_future(None).await.map_err(|e| e.to_string())?;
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
    fn reads_dnfs_answer() {
        assert_eq!(version_in("\nphosphor-watch.x86_64   0.2.0-1.el10   phosphor\n"), "0.2.0");
        assert_eq!(version_in("phosphor-watch.x86_64 1:0.3.1-2.el10 phosphor"), "0.3.1");
        assert_eq!(version_in(""), "a newer version");
    }
}
