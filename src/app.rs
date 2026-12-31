use crate::{aura::Board, cli::Command, config::Config, ene::Dimm, gpu, lock::Lock, pawn::Bus};
use anyhow::{ensure, Context, Result};
use std::{env, fs, io::ErrorKind, path::PathBuf};

fn path() -> Result<PathBuf> {
    Ok(
        PathBuf::from(env::var_os("APPDATA").context("APPDATA missing")?)
            .join(r"sum-rgb\config.toml"),
    )
}

pub fn read() -> Result<Config> {
    let text = match fs::read_to_string(path()?) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(e.into()),
    };
    let config: Config = toml::from_str(text.trim_start_matches('\u{feff}'))?;
    config.validate()?;
    Ok(config)
}

fn memory(addresses: &[u8], config: &Config, probe: bool) -> Result<()> {
    if addresses.is_empty() {
        return Ok(());
    }
    let bus = Bus::open()?;
    let mut dimms = Vec::new();
    for &address in addresses {
        let dimm =
            Dimm::identify(&bus, address).with_context(|| format!("ENE at {address:#04x}"))?;
        if probe {
            println!(
                "{} ENE AUDA0-E6K5-0101 ({} LEDs) {}",
                dimm.id,
                dimm.count,
                dimm.state(&bus)?
            );
        }
        dimms.push(dimm);
    }
    if !probe {
        for dimm in dimms {
            dimm.apply(&bus, config.effective(&dimm.id))
                .with_context(|| dimm.id.clone())?;
        }
    }
    Ok(())
}

fn optional_gpu(probe: bool) -> Option<gpu::Gpu> {
    match gpu::probe() {
        Ok(card) => {
            if probe {
                println!("gpu Colorful RTX 4070 NVAPI 0x61 B00A");
            }
            Some(card)
        }
        Err(error) => {
            eprintln!("GPU skipped: {error:#}");
            None
        }
    }
}

pub fn run(command: &Command) -> Result<Config> {
    let _lock = Lock::acquire(r"Global\sum-rgb.settings", 10000)?;
    let mut config = read()?;
    if matches!(command, Command::Status) {
        return Ok(config);
    }
    let probe = matches!(command, Command::Probe);
    let wants_board = match command {
        Command::Set(id, _) => {
            matches!(id.as_str(), "all" | "mb" | "argb") || id.starts_with("mb.")
        }
        _ => true,
    };
    let mut ids = Vec::new();
    let board = if config.aura && wants_board {
        let board = Board::open()?;
        if probe {
            println!("ASUS Aura USB 0B05:19AF {}", board.firmware);
        }
        for channel in &board.channels {
            if probe {
                println!("  {} effect {}", channel.id, channel.effect);
            }
            ids.push(channel.id.clone());
        }
        Some(board)
    } else {
        None
    };
    let card = if config.gpu && command.selects("gpu") {
        optional_gpu(probe)
    } else {
        None
    };
    if card.is_some() {
        ids.push("gpu".into());
    }
    let mut addresses = Vec::new();
    for &address in &config.ram_addresses {
        let id = format!("ram.{address:#04x}");
        if command.selects(&id) {
            ids.push(id);
            addresses.push(address);
        }
    }
    if !probe {
        config.update(command, &ids)?;
    }
    ensure!(!ids.is_empty(), "no supported lighting devices");
    for id in &ids {
        config.register(id);
    }

    // Stage the new settings before any lighting writes. Keep disk I/O and
    // other device operations outside the two shared SMBus/PCI mutexes.
    let path = path()?;
    let tmp = path.with_extension("toml.tmp");
    fs::create_dir_all(path.parent().context("invalid config directory")?)?;
    let result = (|| -> Result<()> {
        fs::write(&tmp, toml::to_string_pretty(&config)?)?;
        memory(&addresses, &config, probe)?;
        if !probe {
            if let Some(board) = board {
                board.apply(&config, command)?;
            }
            if let Some(gpu) = card {
                if let Err(error) = gpu.apply(config.effective("gpu")) {
                    if matches!(command, Command::Set(id, _) if id == "gpu") {
                        return Err(error);
                    }
                    eprintln!("GPU skipped: {error:#}");
                }
            }
        }
        fs::rename(&tmp, &path)?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(tmp);
        return Err(
            error.context("settings not committed, retry or run apply to restore saved colors")
        );
    }
    Ok(config)
}
