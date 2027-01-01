#[cfg(windows)]
mod app;
#[cfg(windows)]
mod aura;
mod cli;
mod color;
#[cfg(any(windows, test))]
mod config;
#[cfg(any(windows, test))]
mod display;
#[cfg(windows)]
mod ene;
#[cfg(windows)]
mod gpu;
#[cfg(windows)]
mod lock;
#[cfg(windows)]
mod pawn;
#[cfg(any(windows, test))]
mod protocol;
#[cfg(windows)]
mod tray;

fn main() -> std::process::ExitCode {
    match execute() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sum-rgb: {e:#}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn execute() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let command = cli::Command::parse(&args.iter().map(String::as_str).collect::<Vec<_>>())?;
    if command == cli::Command::Help {
        println!("{}", cli::USAGE);
        return Ok(());
    }
    #[cfg(not(windows))]
    anyhow::bail!("hardware controls require Windows x64");
    #[cfg(windows)]
    {
        if command == cli::Command::Tray {
            return tray::run();
        }
        if command == cli::Command::Probe {
            display::ccd::probe();
        }
        let config = app::run(&command)?;
        println!("configured power: {}", if config.on { "on" } else { "off" });
        for (id, color) in &config.colors {
            println!("{id} {color}");
        }
        Ok(())
    }
}
