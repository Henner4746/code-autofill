//! codehop-companion: the Codehop PC companion.
//!
//!   codehop-companion [run [--log]]                  run the companion (--log: write companion.log in the data dir)
//!   codehop-companion setup [tokens|gmail|outlook|phone]
//!   codehop-companion doctor                         read-only self-check
//!   codehop-companion update [--check]               check for a new version now and install it (--check: only report)
//!   codehop-companion autostart install|remove [--what-if]

use codehop_companion::{app, autostart, config, doctor, log::Log, setup, t, update};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime")
}

fn usage() -> i32 {
    eprintln!("{}", t!("cli.usage"));
    2
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--")
        .collect();
    let code = match args.as_slice() {
        [] | ["run"] => runtime().block_on(app::run(Log::console())),
        ["run", "--log"] | ["--log"] => {
            let path = config::data_dir().join("companion.log");
            match Log::file(&path) {
                Ok(log) => runtime().block_on(app::run(log)),
                Err(e) => {
                    eprintln!("{}: {e}", path.display());
                    1
                }
            }
        }
        ["setup"] => runtime().block_on(setup::main(None)),
        ["setup", what @ ("tokens" | "gmail" | "outlook" | "phone")] => {
            runtime().block_on(setup::main(Some(what)))
        }
        ["doctor"] => runtime().block_on(async {
            // Only the message: a stack or error object could drag secrets along
            doctor::main().await
        }),
        ["update"] => runtime().block_on(update::cli::main(false)),
        ["update", "--check"] => runtime().block_on(update::cli::main(true)),
        ["autostart", "install"] => autostart::run(false, false),
        ["autostart", "install", "--what-if"] => autostart::run(false, true),
        ["autostart", "remove"] => autostart::run(true, false),
        ["autostart", "remove", "--what-if"] => autostart::run(true, true),
        ["--version" | "-V"] => {
            println!("codehop-companion {}", env!("CARGO_PKG_VERSION"));
            0
        }
        _ => usage(),
    };
    std::process::exit(code);
}
