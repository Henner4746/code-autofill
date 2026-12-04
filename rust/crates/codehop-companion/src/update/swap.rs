//! Replacing the running executable and starting the new one (Windows).
//!
//! Windows does not let a running program's file be deleted or overwritten, but it does let it be renamed: the
//! loaded image stays mapped under its new name. So an update works with three names in the program's folder:
//!
//! - `codehop-companion.exe.new`: the download. It is checked (size and SHA-256 from the signed manifest) before it
//!   is used and deleted when a check fails.
//! - `codehop-companion.exe`: the program. [`swap`] renames the running file to `.old` and the verified `.new` to
//!   this name; if the second rename fails, the first is undone.
//! - `codehop-companion.exe.old`: the previous version, still in use by the process that installed the update until
//!   it exits. [`cleanup`] deletes it (and a leftover `.new`) when the next process starts, retrying while the old
//!   process still holds it.
//!
//! The new program is started through a [`Relauncher`], so the tests can check the whole sequence without starting
//! a real process. [`rollback`] puts the previous version back when the new one does not come up.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use codehop_core::update::{FileEntry, Sha256Check, UpdateError};

use crate::doctor::BoxFuture;

/// Environment variable the new process is started with: the version it replaced. The new process then retries
/// binding its port for a while (the old one has just closed it) and logs the update.
pub const UPDATED_FROM_ENV: &str = "CODEHOP_UPDATED_FROM";

/// The program file and its two update companions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub exe: PathBuf,
    pub new: PathBuf,
    pub old: PathBuf,
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s: OsString = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

impl Paths {
    /// `<exe>`, `<exe>.new` and `<exe>.old`.
    pub fn for_exe(exe: &Path) -> Paths {
        Paths {
            exe: exe.to_path_buf(),
            new: with_suffix(exe, ".new"),
            old: with_suffix(exe, ".old"),
        }
    }

    /// The paths of the running program, if its location is known.
    pub fn current() -> Option<Paths> {
        std::env::current_exe().ok().map(|e| Paths::for_exe(&e))
    }

    /// The folder the program is in.
    pub fn dir(&self) -> &Path {
        self.exe.parent().unwrap_or_else(|| Path::new("."))
    }
}

/// Whether a file can be created and deleted in `dir` (no write access, e.g. under `C:\Program Files`, means no
/// automatic updates). Creates and deletes one empty probe file.
pub fn dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(
        ".codehop-update-probe-{}",
        crate::util::random_token(6)
    ));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(f) => {
            drop(f);
            std::fs::remove_file(&probe).is_ok()
        }
        Err(_) => false,
    }
}

fn remove_if_present(path: &Path) -> bool {
    match std::fs::remove_file(path) {
        Ok(()) => true,
        Err(e) => e.kind() == io::ErrorKind::NotFound,
    }
}

/// Deletes a leftover `.old` (the previous version) and `.new` (an interrupted download or a rolled back version).
/// Returns `true` when both are gone; `false` while a file is still in use (the previous process has not exited
/// yet): call again later.
pub fn cleanup(paths: &Paths) -> bool {
    let old = remove_if_present(&paths.old);
    let new = remove_if_present(&paths.new);
    old && new
}

/// Checks a file on disk against a manifest entry (size, then SHA-256), as the download was checked. Run again
/// right before [`swap`], so a file changed while the install waited is not used.
pub fn verify_file(path: &Path, entry: &FileEntry) -> Result<(), VerifyError> {
    let mut f = std::fs::File::open(path).map_err(VerifyError::Io)?;
    let mut check = Sha256Check::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(VerifyError::Io)?;
        if n == 0 {
            break;
        }
        check.update(&buf[..n]);
        if check.len() > entry.size {
            break;
        }
    }
    check.finish_entry(entry).map_err(VerifyError::Check)
}

/// Why [`verify_file`] refused a file.
#[derive(Debug)]
pub enum VerifyError {
    Io(io::Error),
    Check(UpdateError),
}

impl std::fmt::Display for VerifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VerifyError::Io(e) => write!(f, "cannot read the download: {e}"),
            VerifyError::Check(e) => e.fmt(f),
        }
    }
}

/// Puts the verified `.new` in place of the program: the running file becomes `.old`, `.new` becomes the program.
/// A stale `.old` that cannot be deleted stops the swap before anything is renamed; if moving `.new` fails, the
/// program file is renamed back.
pub fn swap(paths: &Paths) -> io::Result<()> {
    if !remove_if_present(&paths.old) {
        return Err(io::Error::other(format!(
            "{} is still in use",
            paths.old.display()
        )));
    }
    std::fs::rename(&paths.exe, &paths.old)?;
    if let Err(e) = std::fs::rename(&paths.new, &paths.exe) {
        let _ = std::fs::rename(&paths.old, &paths.exe);
        return Err(e);
    }
    Ok(())
}

/// Undoes [`swap`] after the new program did not come up: the new file is renamed back to `.new` (renaming works
/// even while a killed process still holds it; the next [`cleanup`] deletes it) and `.old` becomes the program again.
pub fn rollback(paths: &Paths) -> io::Result<()> {
    if paths.exe.exists() {
        let _ = remove_if_present(&paths.new);
        std::fs::rename(&paths.exe, &paths.new)?;
    }
    std::fs::rename(&paths.old, &paths.exe)
}

/// A started program, as far as the update needs it.
pub trait Child: Send {
    /// Whether it has already exited (it crashed or could not bind its port).
    fn exited(&mut self) -> bool;
    /// Ends it (used before a rollback).
    fn kill(&mut self);
}

/// Starts the new version and tells when it is ready. [`SystemRelauncher`] is the real one; the tests use a fake.
pub trait Relauncher: Send + Sync {
    /// Starts `exe` with `args` in `cwd`, detached from this process, with [`UPDATED_FROM_ENV`] set to `from`.
    fn spawn(
        &self,
        exe: &Path,
        args: &[OsString],
        cwd: &Path,
        from: &str,
    ) -> io::Result<Box<dyn Child>>;
    /// Whether the companion now answering on the port reports `version`.
    fn ready<'a>(&'a self, version: &'a str) -> BoxFuture<'a, bool>;
}

/// Starts the real program and asks its `GET /health` for the version.
pub struct SystemRelauncher {
    /// The address `/health` is asked on (`127.0.0.1` for a wildcard bind).
    pub host: String,
    pub port: u16,
}

struct SystemChild(std::process::Child);

impl Child for SystemChild {
    fn exited(&mut self) -> bool {
        !matches!(self.0.try_wait(), Ok(None))
    }

    fn kill(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(windows)]
fn spawn_detached(cmd: &mut std::process::Command) -> io::Result<std::process::Child> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Task Scheduler runs the companion inside a job object. Breaking away keeps the new process alive whatever
    // happens to that job once this process exits; a job that does not allow it makes CreateProcess fail with
    // "access denied", and then the process is started inside the job (it outlives this one there as well).
    cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB);
    match cmd.spawn() {
        Ok(c) => Ok(c),
        Err(_) => {
            cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
            cmd.spawn()
        }
    }
}

#[cfg(not(windows))]
fn spawn_detached(cmd: &mut std::process::Command) -> io::Result<std::process::Child> {
    cmd.spawn()
}

impl Relauncher for SystemRelauncher {
    fn spawn(
        &self,
        exe: &Path,
        args: &[OsString],
        cwd: &Path,
        from: &str,
    ) -> io::Result<Box<dyn Child>> {
        let mut cmd = std::process::Command::new(exe);
        cmd.args(args)
            .current_dir(cwd)
            .env(UPDATED_FROM_ENV, OsStr::new(from))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        Ok(Box::new(SystemChild(spawn_detached(&mut cmd)?)))
    }

    fn ready<'a>(&'a self, version: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            crate::doctor::health_version(&self.host, self.port)
                .await
                .is_some_and(|v| v == version)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("codehop-swap-{}", crate::util::random_token(6)));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn entry(bytes: &[u8]) -> FileEntry {
        FileEntry {
            name: "codehop-companion.exe".into(),
            size: bytes.len() as u64,
            sha256: codehop_core::update::sha256_hex(bytes),
            version_code: None,
        }
    }

    #[test]
    fn paths_and_write_probe() {
        let p = Paths::for_exe(Path::new("C:/x/codehop-companion.exe"));
        assert_eq!(p.new, PathBuf::from("C:/x/codehop-companion.exe.new"));
        assert_eq!(p.old, PathBuf::from("C:/x/codehop-companion.exe.old"));
        assert_eq!(p.dir(), Path::new("C:/x"));
        let d = temp_dir();
        assert!(dir_writable(&d));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "probe removed");
        assert!(!dir_writable(&d.join("missing")));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn verify_file_checks_size_and_hash() {
        let d = temp_dir();
        let f = d.join("a.new");
        std::fs::write(&f, b"new program").unwrap();
        assert!(verify_file(&f, &entry(b"new program")).is_ok());
        assert!(matches!(
            verify_file(&f, &entry(b"new progran")),
            Err(VerifyError::Check(UpdateError::HashMismatch))
        ));
        assert!(matches!(
            verify_file(&f, &entry(b"new")),
            Err(VerifyError::Check(UpdateError::SizeMismatch { .. }))
        ));
        assert!(matches!(
            verify_file(&d.join("missing"), &entry(b"x")),
            Err(VerifyError::Io(_))
        ));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn swap_rollback_and_cleanup() {
        let d = temp_dir();
        let p = Paths::for_exe(&d.join("codehop-companion.exe"));
        std::fs::write(&p.exe, b"v1").unwrap();
        std::fs::write(&p.new, b"v2").unwrap();
        std::fs::write(&p.old, b"stale").unwrap();
        swap(&p).unwrap();
        assert_eq!(std::fs::read(&p.exe).unwrap(), b"v2");
        assert_eq!(std::fs::read(&p.old).unwrap(), b"v1");
        assert!(!p.new.exists());
        rollback(&p).unwrap();
        assert_eq!(std::fs::read(&p.exe).unwrap(), b"v1");
        assert_eq!(std::fs::read(&p.new).unwrap(), b"v2", "kept for cleanup");
        assert!(!p.old.exists());
        assert!(cleanup(&p));
        assert!(!p.new.exists() && !p.old.exists());
        assert_eq!(std::fs::read(&p.exe).unwrap(), b"v1");
        // Nothing to clean up is fine as well
        assert!(cleanup(&p));
        // A missing .new: the program file is left as it was
        assert!(swap(&p).is_err());
        assert_eq!(std::fs::read(&p.exe).unwrap(), b"v1");
        assert!(!p.old.exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
