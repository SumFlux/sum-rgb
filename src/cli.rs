use crate::color::RgbColor;
use anyhow::{bail, Result};

pub const USAGE: &str = "sum-rgb [tray|apply|probe|on|off|toggle|status|set <target> <#RRGGBB>]
Targets: all, mb, argb, ram or an exact ID from probe. Quote # colors in PowerShell.";

#[derive(Debug, PartialEq)]
pub enum Command {
    Tray,
    Apply,
    Probe,
    Status,
    Help,
    Power(bool),
    Toggle,
    Set(String, RgbColor),
}

impl Command {
    pub fn parse(args: &[&str]) -> Result<Self> {
        Ok(match args {
            [] | ["tray"] => Self::Tray,
            ["apply"] => Self::Apply,
            ["probe"] => Self::Probe,
            ["status"] => Self::Status,
            ["on"] => Self::Power(true),
            ["off"] => Self::Power(false),
            ["toggle"] => Self::Toggle,
            ["set", target, color] => Self::Set(target.to_ascii_lowercase(), color.parse()?),
            ["help" | "-h" | "--help"] => Self::Help,
            _ => bail!(USAGE),
        })
    }
}

#[test]
fn exact_arguments() {
    assert_eq!(Command::parse(&[]).unwrap(), Command::Tray);
    assert_eq!(
        Command::parse(&["set", "ram", "#000000"]).unwrap(),
        Command::Set("ram".into(), RgbColor::BLACK)
    );
    assert!(Command::parse(&["off", "ram"]).is_err());
    assert!(Command::parse(&["set", "ram"]).is_err());
}
