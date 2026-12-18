use std::process::ExitCode;

use finalsight_core::{Config, Error, Inference};

#[cfg(target_os = "macos")]
mod macos;

fn main() -> ExitCode {
    let arg = std::env::args_os().nth(1);
    if arg.as_deref().is_some_and(|arg| arg == "--version") {
        let channel = if cfg!(feature = "experimental") {
            "experimental"
        } else {
            "stable"
        };
        println!("finalsight {} ({channel})", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    if cfg!(target_os = "macos") {
        println!("backend: macOS");
    } else {
        println!("no backend");
    }
    let config = std::env::current_exe()
        .map_err(|error| Error::new(format!("Could not find the finalsight executable. {error}")))
        .and_then(|exe| {
            let mut config = Config::load(&exe.with_file_name("config.json"))?;
            config.apply_env()?;
            Ok(config)
        });
    match config.and_then(|config| run(config, arg.as_deref().is_some_and(|arg| arg == "--check")))
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("finalsight: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(config: Config, check: bool) -> finalsight_core::Result<()> {
    if config.mock {
        println!("MOCK MODE enabled. Network disabled.");
    } else if check {
        match Inference::check(&config) {
            Ok(()) => println!("inference: live endpoint configured"),
            Err(error) => println!("inference: {error}"),
        }
    }
    #[cfg(target_os = "macos")]
    {
        macos::run(config, check)
    }
    #[cfg(not(target_os = "macos"))]
    {
        if check && !cfg!(feature = "experimental") && std::env::var_os("WAYLAND_DISPLAY").is_some()
        {
            println!("Wayland: unadvertised in the stable build");
        }
        Ok(())
    }
}
