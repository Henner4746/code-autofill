//! `codehop-release`: see the crate documentation in `lib.rs` and docs/maintainers/releasing.md.

use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match codehop_release::run(&args, &|name| std::env::var(name).ok()) {
        Ok(out) => {
            let mut stdout = std::io::stdout().lock();
            if stdout
                .write_all(out.stdout.as_bytes())
                .and_then(|()| stdout.flush())
                .is_err()
            {
                return ExitCode::from(1);
            }
            eprint!("{}", out.stderr);
            ExitCode::SUCCESS
        }
        Err(failure) => {
            eprintln!("codehop-release: {}", failure.message.trim_end());
            ExitCode::from(u8::try_from(failure.code).unwrap_or(1))
        }
    }
}
