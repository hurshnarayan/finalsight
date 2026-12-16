use std::process::ExitCode;

use lens_core::{Config, Error};

fn main() -> ExitCode {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--version")
    {
        let channel = if cfg!(feature = "experimental") {
            "experimental"
        } else {
            "stable"
        };
        println!("lens {} ({channel})", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    println!("no backend");
    let config = std::env::current_exe()
        .map_err(|error| Error::new(format!("Could not find the lens executable. {error}")))
        .and_then(|exe| Config::load(&exe.with_file_name("config.json")));
    match config {
        Ok(config) => {
            if config.mock {
                println!("MOCK MODE enabled. Network disabled.");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("lens: {error}");
            ExitCode::FAILURE
        }
    }
}
