use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::ExitCode;

use finalsight_core::{Config, Error, Inference};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(all(target_os = "linux", feature = "experimental"))]
mod wayland;

fn main() -> ExitCode {
    let arg = std::env::args_os().nth(1);
    let arg = arg.as_deref();
    if arg == Some(OsStr::new("--version")) {
        let channel = if cfg!(feature = "experimental") {
            "experimental"
        } else {
            "stable"
        };
        println!("finalsight {} ({channel})", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    #[cfg(all(target_os = "linux", feature = "experimental"))]
    if arg == Some(OsStr::new("--show")) {
        if wayland::show_running() {
            return ExitCode::SUCCESS;
        }
    } else if let Some(command) = arg.filter(|arg| *arg != "--check") {
        return report(wayland::send_command(command));
    }

    if cfg!(target_os = "macos") {
        println!("backend: macOS");
    } else if !cfg!(all(target_os = "linux", feature = "experimental")) {
        println!("no backend");
    }
    report(config_path().and_then(|path| {
        #[cfg(all(target_os = "linux", feature = "experimental"))]
        wayland::apply_dotenv(&path);
        let mut config = Config::load(&path)?;
        config.apply_env()?;
        run(config, arg)
    }))
}

fn config_path() -> finalsight_core::Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|error| {
        Error::new(format!("Could not find the finalsight executable. {error}"))
    })?;
    #[cfg(all(target_os = "linux", feature = "experimental"))]
    {
        wayland::config_path(&exe)
    }
    #[cfg(not(all(target_os = "linux", feature = "experimental")))]
    {
        Ok(exe.with_file_name("config.json"))
    }
}

fn report(result: finalsight_core::Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("finalsight: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(config: Config, arg: Option<&OsStr>) -> finalsight_core::Result<()> {
    let check = arg == Some(OsStr::new("--check"));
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
        wayland::run(config, check, arg == Some(OsStr::new("--show")))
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
