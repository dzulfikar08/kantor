//! Per-user directories that differ by platform.
//!
//! Linux and macOS keep config in `$XDG_CONFIG_HOME/kantor` and state in
//! `$XDG_STATE_HOME/kantor` (see [`crate::settings`], [`crate::session`]).
//! Windows uses the folders Windows apps are expected to:
//!
//! ```text
//! settings   %APPDATA%\Kantor            (roams with the user's profile)
//! state      %LOCALAPPDATA%\Kantor       (session, updater; this machine only)
//! ```
//!
//! Data that users may need to find (recovery copies) goes where each OS
//! expects it ([`data_dir`]).
//!
//! The Mac App Store build ([`crate::SANDBOXED`]) keeps all of it in its
//! sandbox container, `~/Library/Containers/com.dzulfikar.kantor/Data`,
//! which is its [`home_dir`]: macOS points `HOME` there for the app, and
//! `kantor` run from Terminal (same sandbox, same container) works it out
//! from the real `HOME`. The `XDG_*` variables are ignored there, so the
//! app and the command line always agree.

use std::path::PathBuf;

/// An absolute directory from an environment variable.
fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// The user's home folder: `HOME`, else (Windows) `USERPROFILE`. In the
/// sandboxed store build: the sandbox container's home (see the module
/// docs); the user's own home is [`user_home_dir`].
pub fn home_dir() -> Option<PathBuf> {
    let home = env_dir("HOME").or_else(|| {
        if cfg!(windows) {
            env_dir("USERPROFILE")
        } else {
            None
        }
    })?;
    Some(if crate::SANDBOXED {
        container_home(&home)
    } else {
        home
    })
}

/// The user's own home folder, also in the sandboxed store build (where
/// [`home_dir`] is the container). For reading what the sandbox lets every
/// app read there, such as `~/Library/Fonts`.
pub fn user_home_dir() -> Option<PathBuf> {
    if crate::SANDBOXED {
        Some(real_home(&env_dir("HOME")?))
    } else {
        home_dir()
    }
}

/// Where save panels start for documents that have no folder yet: the
/// user's Documents folder (on Windows wherever it was moved to, such as
/// OneDrive; on Linux as xdg-user-dirs has it), else their home.
pub fn new_files_dir() -> Option<PathBuf> {
    let home = user_home_dir();
    if crate::SANDBOXED {
        // The app can't look there itself; the save panel can.
        return Some(home?.join("Documents"));
    }
    existing_or_home(dirs::document_dir(), home)
}

fn existing_or_home(documents: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    documents.filter(|d| d.is_dir()).or(home)
}

/// An `XDG_*` base directory, unless sandboxed (see the module docs).
pub(crate) fn xdg_dir(var: &str) -> Option<PathBuf> {
    if crate::SANDBOXED { None } else { env_dir(var) }
}

/// The container's `Data` folder as seen from `home`: `home` itself when
/// macOS already pointed `HOME` into the container, else the container
/// under `home`.
fn container_home(home: &std::path::Path) -> PathBuf {
    let suffix = container_suffix();
    if home.ends_with(&suffix) {
        home.to_path_buf()
    } else {
        home.join(suffix)
    }
}

/// The user's real home from `home`, which may be the container.
fn real_home(home: &std::path::Path) -> PathBuf {
    let suffix = container_suffix();
    let mut real = home.to_path_buf();
    if home.ends_with(&suffix) {
        for _ in suffix.components() {
            real.pop();
        }
    }
    real
}

fn container_suffix() -> PathBuf {
    ["Library", "Containers", crate::BUNDLE_ID, "Data"]
        .iter()
        .collect()
}

/// Windows: `%APPDATA%\Kantor`, where settings.toml lives.
pub fn windows_config_dir() -> Option<PathBuf> {
    Some(env_dir("APPDATA")?.join("Kantor"))
}

/// Windows: `%LOCALAPPDATA%\Kantor`, for the session and the updater's state.
pub fn windows_state_dir() -> Option<PathBuf> {
    Some(env_dir("LOCALAPPDATA")?.join("Kantor"))
}

/// Kantor's per-user data directory:
///
/// | OS      | Directory                                       |
/// |---------|-------------------------------------------------|
/// | Linux   | `$XDG_DATA_HOME/kantor` (`~/.local/share/kantor`) |
/// | macOS   | `~/Library/Application Support/Kantor`          |
/// | Windows | `%LOCALAPPDATA%\Kantor` (else `%APPDATA%\Kantor`) |
///
/// `KANTOR_DATA_DIR` overrides it on every OS (tests, portable installs).
pub fn data_dir() -> Option<PathBuf> {
    if let Some(dir) = env_dir("KANTOR_DATA_DIR") {
        return Some(dir);
    }
    platform_data_dir()
}

#[cfg(target_os = "macos")]
fn platform_data_dir() -> Option<PathBuf> {
    Some(home_dir()?.join("Library/Application Support/Kantor"))
}

#[cfg(windows)]
fn platform_data_dir() -> Option<PathBuf> {
    env_dir("LOCALAPPDATA")
        .or_else(|| env_dir("APPDATA"))
        .or_else(|| Some(home_dir()?.join("AppData").join("Local")))
        .map(|d| d.join("Kantor"))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn platform_data_dir() -> Option<PathBuf> {
    let base = xdg_dir("XDG_DATA_HOME").or_else(|| Some(home_dir()?.join(".local/share")))?;
    Some(base.join("kantor"))
}

/// Kantor's per-user cache directory (cloud working copies lived here
/// before 0.5; now they are in [`data_dir`]):
///
/// | OS      | Directory                                         |
/// |---------|---------------------------------------------------|
/// | Linux   | `$XDG_CACHE_HOME/kantor` (`~/.cache/kantor`)      |
/// | macOS   | `~/Library/Caches/Kantor`                         |
/// | Windows | `%LOCALAPPDATA%\Kantor\Cache`                     |
///
/// `KANTOR_CACHE_DIR` overrides it on every OS (tests, portable installs).
pub fn cache_dir() -> Option<PathBuf> {
    if let Some(dir) = env_dir("KANTOR_CACHE_DIR") {
        return Some(dir);
    }
    if cfg!(windows) {
        return Some(windows_state_dir()?.join("Cache"));
    }
    if cfg!(target_os = "macos") {
        return Some(home_dir()?.join("Library/Caches/Kantor"));
    }
    let base = xdg_dir("XDG_CACHE_HOME").or_else(|| Some(home_dir()?.join(".cache")))?;
    Some(base.join("kantor"))
}

/// The user's font folder when the sandbox hides it from libraries that
/// look in `$HOME/Library/Fonts` (fontdb): `~/Library/Fonts` in the
/// sandboxed store build, else `None` (they find it themselves).
pub fn sandboxed_user_fonts_dir() -> Option<PathBuf> {
    if crate::SANDBOXED {
        Some(user_home_dir()?.join("Library/Fonts"))
    } else {
        None
    }
}

/// Where Print puts the PDF it hands to the system's PDF viewer:
/// `<temp>/kantor-print-<pid>/<stem>.pdf` (the folder is created). The
/// viewer may still be reading it after Kantor quits, so it isn't deleted.
pub fn print_pdf_path(stem: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("kantor-print-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let stem: String = stem
        .chars()
        .map(|c| if std::path::is_separator(c) { '_' } else { c })
        .collect();
    let stem = if stem.trim().is_empty() {
        "Kantor"
    } else {
        stem.as_str()
    };
    Ok(dir.join(format!("{stem}.pdf")))
}

/// The account's full name (the passwd GECOS field on Unix), else the
/// login name, else "Kantor".
pub fn user_full_name() -> String {
    let login = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default();
    #[cfg(unix)]
    if !login.is_empty()
        && let Ok(passwd) = std::fs::read_to_string("/etc/passwd")
        && let Some(gecos) = passwd
            .lines()
            .find(|l| l.split(':').next() == Some(login.as_str()))
            .and_then(|l| l.split(':').nth(4))
            .and_then(|g| g.split(',').next())
            .map(str::trim)
            .filter(|g| !g.is_empty())
    {
        return gecos.to_owned();
    }
    if login.is_empty() {
        "Kantor".to_owned()
    } else {
        login
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn container_paths() {
        let data = "/Users/ana/Library/Containers/com.dzulfikar.kantor/Data";
        // macOS already set HOME to the container (the app).
        assert_eq!(container_home(Path::new(data)), Path::new(data));
        // Run from Terminal: HOME is the real home.
        assert_eq!(container_home(Path::new("/Users/ana")), Path::new(data));
        assert_eq!(real_home(Path::new(data)), Path::new("/Users/ana"));
        assert_eq!(real_home(Path::new("/Users/ana")), Path::new("/Users/ana"));
        // Another app's container isn't ours.
        let other = "/Users/ana/Library/Containers/com.example.other/Data";
        assert_eq!(real_home(Path::new(other)), Path::new(other));
    }

    #[test]
    fn new_files_go_to_documents() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path().to_path_buf();
        let documents = home.join("OneDrive").join("Documents");
        let pick = || existing_or_home(Some(documents.clone()), Some(home.clone()));
        assert_eq!(pick(), Some(home.clone()), "no such folder");
        std::fs::create_dir_all(&documents).unwrap();
        assert_eq!(pick(), Some(documents.clone()));
        assert_eq!(existing_or_home(None, Some(home.clone())), Some(home));
        if cfg!(windows) {
            let dir = new_files_dir().unwrap();
            assert!(dir.ends_with("Documents"), "{}", dir.display());
        }
    }

    #[test]
    fn unsandboxed_build_uses_home_as_is() {
        if !crate::SANDBOXED {
            assert_eq!(sandboxed_user_fonts_dir(), None);
            assert_eq!(xdg_dir("PATH"), env_dir("PATH"));
        }
    }
}
