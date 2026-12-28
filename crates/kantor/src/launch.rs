//! Starting another Kantor from this one.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use kantor_update::InstallKind;

/// The executable that starts Kantor: the `.AppImage` file itself when
/// running from one (the binary inside lives on a mount that disappears when
/// this process exits), else this binary. (`$APPIMAGE` alone doesn't say:
/// a terminal that is an AppImage passes its own on.)
pub fn exe_path() -> io::Result<PathBuf> {
    if let InstallKind::AppImage { path } = InstallKind::detect() {
        return Ok(path);
    }
    let exe = std::env::current_exe()?;
    // Linux, after the package manager replaced the running binary.
    if let Some(path) = exe.to_str().and_then(|e| e.strip_suffix(" (deleted)"))
        && !exe.exists()
    {
        return Ok(path.into());
    }
    Ok(exe)
}

/// Start Kantor with `args`, detached: it outlives this process, and a
/// Ctrl+C for this one doesn't reach it.
pub fn start(args: impl IntoIterator<Item = OsString>) -> io::Result<()> {
    let exe = exe_path()?;
    log::info!("starting {}", exe.display());
    let mut cmd = Command::new(&exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if matches!(InstallKind::detect(), InstallKind::AppImage { .. }) {
        // The new AppImage runtime sets its own.
        for k in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
            cmd.env_remove(k);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
        cmd.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", exe.display())))?;
    // Collect it when it ends, or it stays a zombie as long as this runs.
    let _ = std::thread::Builder::new()
        .name("kantor-child".into())
        .spawn(move || child.wait());
    Ok(())
}
