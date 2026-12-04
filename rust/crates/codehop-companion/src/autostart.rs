//! `codehop-companion autostart install|remove [--what-if]`: the Task Scheduler task "Codehop" that starts the
//! companion hidden at every sign-in (replaces companion/scripts/autostart.ps1 and run-hidden.ps1).
//!
//! The work is done by an embedded PowerShell script (the ScheduledTasks and NetSecurity cmdlets have no stable
//! command-line equivalent for every setting used here), written to a temporary file and run with the path of this
//! executable. The task runs `codehop-companion.exe run --log` in a hidden PowerShell window; the program writes
//! `%USERPROFILE%\.code-autofill\companion.log` itself (moved to `companion.log.1` above 5 MB).

/// The script, with `-Exe <path>`, `-Remove` and `-WhatIf` parameters.
pub const SCRIPT: &str = include_str!("autostart.ps1");

/// Writes the script to a temporary file (UTF-8 with BOM, so Windows PowerShell 5.1 reads it as UTF-8).
pub fn write_script(dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let path = dir.join(format!(
        "codehop-autostart-{}.ps1",
        crate::util::random_token(6)
    ));
    let mut data = vec![0xEF, 0xBB, 0xBF];
    data.extend_from_slice(SCRIPT.as_bytes());
    std::fs::write(&path, data)?;
    Ok(path)
}

/// Installs or removes the autostart; returns the exit code of the script.
pub fn run(remove: bool, what_if: bool) -> i32 {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let script = match write_script(&std::env::temp_dir()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
    ])
    .arg(&script)
    .arg("-Exe")
    .arg(&exe);
    if remove {
        cmd.arg("-Remove");
    }
    if what_if {
        cmd.arg("-WhatIf");
    }
    let code = match cmd.status() {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("powershell.exe: {e}");
            1
        }
    };
    let _ = std::fs::remove_file(&script);
    code
}

#[cfg(all(test, windows))]
mod tests;
