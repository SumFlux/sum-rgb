use crate::{cli::Command, color::RgbColor};
use anyhow::{bail, ensure, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub on: bool,
    pub follow_display: bool,
    pub hotkey: String,
    pub aura: bool,
    pub ram_addresses: Vec<u8>,
    pub gpu: bool,
    pub colors: BTreeMap<String, RgbColor>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            on: true,
            follow_display: true,
            hotkey: "Ctrl+Alt+L".into(),
            aura: true,
            ram_addresses: vec![0x71, 0x73],
            gpu: true,
            colors: BTreeMap::new(),
        }
    }
}

impl Command {
    pub fn selects(&self, id: &str) -> bool {
        let Command::Set(target, _) = self else {
            return true;
        };
        match target.as_str() {
            "all" => true,
            "mb" => id.starts_with("mb."),
            "argb" => id.starts_with("mb.argb"),
            "ram" => id.starts_with("ram."),
            _ => id == target,
        }
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim_start_matches('\u{feff}');
        ensure!(!text.trim().is_empty(), "config file is empty");
        let config: Self = toml::from_str(text)?;
        config.validate()?;
        Ok(config)
    }

    pub fn is_enabled_target(&self, id: &str) -> bool {
        match id {
            "gpu" => self.gpu,
            id if id.starts_with("mb.") => self.aura && id.len() > 3,
            id if id.starts_with("ram.") => self
                .ram_addresses
                .iter()
                .any(|a| id == format!("ram.{a:#04x}")),
            _ => false,
        }
    }

    pub fn validate(&self) -> Result<()> {
        for (index, address) in self.ram_addresses.iter().enumerate() {
            ensure!(
                (0x70..=0x77).contains(address) && !self.ram_addresses[..index].contains(address),
                "invalid or repeated ENE address {address:#04x}"
            );
        }
        Ok(())
    }

    pub fn register(&mut self, id: &str) {
        self.colors
            .entry(id.to_owned())
            .or_insert(if id.starts_with("ram.") {
                RgbColor::BLACK
            } else {
                RgbColor::WARM_WHITE
            });
    }

    pub fn effective(&self, id: &str) -> RgbColor {
        if self.on {
            self.colors[id]
        } else {
            RgbColor::BLACK
        }
    }

    pub fn update(&mut self, cmd: &Command, ids: &[String]) -> Result<()> {
        match cmd {
            Command::Power(on) => self.on = *on,
            Command::Toggle => self.on = !self.on,
            Command::Set(target, color) => {
                let mut found = false;
                for id in ids {
                    if cmd.selects(id) {
                        self.colors.insert(id.clone(), *color);
                        found = true;
                    }
                }
                ensure!(found, "target '{target}' unavailable, run probe");
            }
            Command::Apply => {}
            _ => bail!("expected a lighting command"),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_config_requires_content() {
        for text in ["", " \r\n\t", "\u{feff}", "\u{feff} \r\n"] {
            assert_eq!(
                Config::parse(text).unwrap_err().to_string(),
                "config file is empty"
            );
        }
        for text in ["on = false", "\u{feff}on = false"] {
            assert_eq!(
                Config::parse(text).unwrap(),
                Config {
                    on: false,
                    ..Config::default()
                }
            );
        }
        assert!(Config::parse("ram_addresses = [0x50]").is_err());
    }

    #[test]
    fn display_following_defaults_on_for_legacy_configs() {
        let legacy = Config::parse("on = false").unwrap();
        assert!(legacy.follow_display);
        assert!(!legacy.on);
        assert!(
            !Config::parse("follow_display = false")
                .unwrap()
                .follow_display
        );
    }

    #[test]
    fn menu_only_lists_enabled_devices() {
        let mut cfg = Config::default();
        let ids = ["gpu", "mb.argb1", "mb.fixed1", "ram.0x71", "ram.0x73"];
        assert!(ids.iter().all(|id| cfg.is_enabled_target(id)));
        for id in [
            "all", "mb", "mb.", "argb", "ram", "ram.0x72", "ram.113", "gup",
        ] {
            assert!(!cfg.is_enabled_target(id));
        }
        cfg.gpu = false;
        cfg.aura = false;
        cfg.ram_addresses = vec![0x73];
        let visible: Vec<_> = ids
            .into_iter()
            .filter(|id| cfg.is_enabled_target(id))
            .collect();
        assert_eq!(visible, ["ram.0x73"]);
    }

    #[test]
    fn power_and_groups() {
        let mut cfg = Config::default();
        let ids = ["mb.fixed1", "mb.argb1", "ram.0x71", "ram.0x73", "gpu"].map(String::from);
        for id in &ids {
            cfg.register(id);
        }
        cfg.update(&Command::Power(false), &ids).unwrap();
        cfg.update(&Command::Set("argb".into(), RgbColor::ICE_BLUE), &ids)
            .unwrap();
        assert!(ids.iter().all(|id| cfg.effective(id).is_black()));
        cfg.update(&Command::Toggle, &ids).unwrap();
        assert_eq!(cfg.effective("mb.argb1"), RgbColor::ICE_BLUE);
        assert_eq!(cfg.effective("mb.fixed1"), RgbColor::WARM_WHITE);
        assert!(cfg.effective("ram.0x71").is_black());
        cfg.update(&Command::Set("ram.0x73".into(), RgbColor::WHITE), &ids)
            .unwrap();
        assert!(cfg.effective("ram.0x71").is_black());
        assert_eq!(cfg.effective("ram.0x73"), RgbColor::WHITE);
        assert!(cfg
            .update(&Command::Set("ghost".into(), RgbColor::WHITE), &ids)
            .is_err());
        cfg.update(&Command::Set("all".into(), RgbColor::MINT), &ids)
            .unwrap();
        assert!(ids.iter().all(|id| cfg.effective(id) == RgbColor::MINT));
        assert_eq!(
            cfg,
            toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap()
        );
    }
    #[test]
    fn validate_addresses() {
        for list in [vec![0x50], vec![0x71, 0x71], vec![0x78]] {
            assert!(Config {
                ram_addresses: list,
                ..Default::default()
            }
            .validate()
            .is_err());
        }
    }
}
