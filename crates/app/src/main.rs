use std::process::ExitCode;

use lens_core::{Config, Error, Inference};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(all(target_os = "linux", feature = "experimental"))]
mod wayland;

fn main() -> ExitCode {
    let arg = std::env::args_os().nth(1);
    if arg.as_deref().is_some_and(|arg| arg == "--version") {
        let channel = if cfg!(feature = "experimental") {
            "experimental"
        } else {
            "stable"
        };
        println!("lens {} ({channel})", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    #[cfg(all(target_os = "linux", feature = "experimental"))]
    if let Some(command) = arg.as_deref().filter(|arg| *arg != "--check") {
        return report(wayland::send_command(command));
    }

    if cfg!(target_os = "macos") {
        println!("backend: macOS");
    } else if !cfg!(all(target_os = "linux", feature = "experimental")) {
        println!("no backend");
    }
    let config = std::env::current_exe()
        .map_err(|error| Error::new(format!("Could not find the lens executable. {error}")))
        .and_then(|exe| {
            let mut config = Config::load(&exe.with_file_name("config.json"))?;
            config.apply_env()?;
            Ok(config)
        });
    report(
        config.and_then(|config| run(config, arg.as_deref().is_some_and(|arg| arg == "--check"))),
    )
}

fn report(result: lens_core::Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("lens: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(config: Config, check: bool) -> lens_core::Result<()> {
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
    #[cfg(all(target_os = "linux", feature = "experimental"))]
    {
        wayland::run(config, check)
    }
    #[cfg(not(any(
        target_os = "macos",
        all(target_os = "linux", feature = "experimental")
    )))]
    {
        if check && !cfg!(feature = "experimental") && std::env::var_os("WAYLAND_DISPLAY").is_some()
        {
            println!("Wayland: unadvertised in the stable build");
        }
        Ok(())
    }
}
