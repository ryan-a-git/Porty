//! Moves Porty.app into Applications so MCP clients store a path that lasts.
//!
//! Failure modes and how each is handled:
//! - /Applications isn't writable (standard account): use ~/Applications.
//! - Copy fails part way: the partial copy is removed and the installed app,
//!   if any, is untouched, because the copy goes to a staging name first.
//! - An older Porty.app is already installed: it is replaced in two renames,
//!   so there is always a complete app at the destination.
//! - Running from a disk image or a translocated (quarantined) copy: the copy
//!   is made from the running bundle and the quarantine flag removed, since
//!   the person already approved opening this build.

use std::{
    ffi::CString,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub enum Location {
    /// In /Applications or ~/Applications.
    Installed,
    /// A build in a Cargo target folder, or a bare binary. Never offered a move.
    Development,
    /// Anywhere else, such as Downloads or a mounted disk image. Carries the bundle path.
    Elsewhere(PathBuf),
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("HOME is set for every macOS login session"))
}

pub fn location(exe: &Path) -> Location {
    let Some(bundle) = exe
        .ancestors()
        .nth(3)
        .filter(|b| b.extension().is_some_and(|e| e == "app"))
    else {
        return Location::Development;
    };
    let parent = bundle.parent().expect("a bundle path has a parent");
    if parent == Path::new("/Applications") || parent == home().join("Applications") {
        Location::Installed
    } else if bundle.components().any(|c| c.as_os_str() == "target") {
        Location::Development
    } else {
        Location::Elsewhere(bundle.to_path_buf())
    }
}

fn writable(dir: &Path) -> bool {
    let Ok(c) = CString::new(dir.as_os_str().as_encoded_bytes()) else {
        return false;
    };
    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
}

fn applications() -> Result<PathBuf, String> {
    let system = PathBuf::from("/Applications");
    if writable(&system) {
        return Ok(system);
    }
    let user = home().join("Applications");
    fs::create_dir_all(&user).map_err(|e| format!("couldn’t create {}: {e}", user.display()))?;
    Ok(user)
}

fn ditto(from: &Path, to: &Path) -> Result<(), String> {
    let status = Command::new("/usr/bin/ditto")
        .arg(from)
        .arg(to)
        .status()
        .map_err(|e| format!("couldn’t run ditto: {e}"))?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("couldn’t copy Porty to {}", to.display()))
}

/// Copies the running bundle into Applications and returns the installed path.
pub fn move_to_applications(bundle: &Path) -> Result<PathBuf, String> {
    let dir = applications()?;
    let dest = dir.join("Porty.app");
    let staging = dir.join(".Porty.app.porty-new");
    let old = dir.join(".Porty.app.porty-old");
    for leftover in [&staging, &old] {
        if leftover.exists() {
            fs::remove_dir_all(leftover)
                .map_err(|e| format!("couldn’t clear {}: {e}", leftover.display()))?;
        }
    }
    if let Err(e) = ditto(bundle, &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }
    // Quarantine survives the copy; the person already approved this build when they opened it.
    let _ = Command::new("/usr/bin/xattr")
        .args(["-dr", "com.apple.quarantine"])
        .arg(&staging)
        .status();
    if dest.exists() {
        fs::rename(&dest, &old).map_err(|e| format!("couldn’t replace {}: {e}", dest.display()))?;
    }
    if let Err(e) = fs::rename(&staging, &dest) {
        if old.exists() {
            let _ = fs::rename(&old, &dest);
        }
        return Err(format!("couldn’t install {}: {e}", dest.display()));
    }
    if old.exists() {
        fs::remove_dir_all(&old).map_err(|e| {
            format!(
                "installed, but couldn’t remove the old copy at {}: {e}",
                old.display()
            )
        })?;
    }
    Ok(dest)
}

/// Opens `app` once this process has exited. The single-instance lock would stop it opening sooner.
pub fn relaunch_after_exit(app: &Path) -> Result<(), String> {
    Command::new("/bin/sh")
        .args([
            "-c",
            "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open \"$2\"",
        ])
        .arg("sh")
        .arg(std::process::id().to_string())
        .arg(app)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("couldn’t schedule the relaunch: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_locations() {
        let exe = |p: &str| PathBuf::from(p).join("Contents/MacOS/porty");
        assert!(matches!(
            location(&exe("/Applications/Porty.app")),
            Location::Installed
        ));
        assert!(matches!(
            location(&home().join("Applications/Porty.app/Contents/MacOS/porty")),
            Location::Installed
        ));
        assert!(matches!(
            location(&exe("/Users/x/Code/Porty/target/Porty.app")),
            Location::Development
        ));
        assert!(matches!(
            location(Path::new("/Users/x/Code/Porty/target/release/porty")),
            Location::Development
        ));
        assert!(
            matches!(location(&exe("/Volumes/Porty/Porty.app")), Location::Elsewhere(b) if b == Path::new("/Volumes/Porty/Porty.app"))
        );
    }
}
