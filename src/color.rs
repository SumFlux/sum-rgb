use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;
use thiserror::Error;

/// 24-bit RGB color value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ColorParseError {
    #[error("invalid color '{0}': expected #RRGGBB, R,G,B, or preset name (off, warm-white, cool-white, ice-blue, amber, mint, white, red, green, blue)")]
    Invalid(String),
}

impl RgbColor {
    pub const BLACK: Self = Self { r: 0, g: 0, b: 0 };
    pub const WARM_WHITE: Self = Self {
        r: 0xFF,
        g: 0xD6,
        b: 0xAA,
    };
    pub const SOFT_WHITE: Self = Self {
        r: 0xFF,
        g: 0xF1,
        b: 0xE0,
    };
    pub const ICE_BLUE: Self = Self {
        r: 0xA8,
        g: 0xD8,
        b: 0xFF,
    };
    pub const AMBER: Self = Self {
        r: 0xFF,
        g: 0x9E,
        b: 0x44,
    };
    pub const MINT: Self = Self {
        r: 0x88,
        g: 0xFF,
        b: 0xCC,
    };
    pub const WHITE: Self = Self {
        r: 0xFF,
        g: 0xFF,
        b: 0xFF,
    };

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    #[cfg(any(windows, test))]
    pub const fn is_black(self) -> bool {
        self.r == 0 && self.g == 0 && self.b == 0
    }

    #[cfg(any(windows, test))]
    /// Convert to Win32 COLORREF (0x00BBGGRR).
    pub const fn to_colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
    }

    #[cfg(any(windows, test))]
    /// Convert from Win32 COLORREF (0x00BBGGRR).
    pub const fn from_colorref(colorref: u32) -> Self {
        Self {
            r: (colorref & 0xFF) as u8,
            g: ((colorref >> 8) & 0xFF) as u8,
            b: ((colorref >> 16) & 0xFF) as u8,
        }
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl fmt::Display for RgbColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl FromStr for RgbColor {
    type Err = ColorParseError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let s = raw.trim();
        let lower = s.to_ascii_lowercase();
        match lower.as_str() {
            "off" | "black" => return Ok(Self::BLACK),
            "warm-white" | "warm" => return Ok(Self::WARM_WHITE),
            "soft-white" => return Ok(Self::SOFT_WHITE),
            "cool-white" | "ice-blue" | "ice" => return Ok(Self::ICE_BLUE),
            "amber" => return Ok(Self::AMBER),
            "mint" => return Ok(Self::MINT),
            "white" => return Ok(Self::WHITE),
            "red" => return Ok(Self::new(0xFF, 0x00, 0x00)),
            "green" => return Ok(Self::new(0x00, 0xFF, 0x00)),
            "blue" => return Ok(Self::new(0x00, 0x00, 0xFF)),
            "cyan" => return Ok(Self::new(0x00, 0xFF, 0xFF)),
            "purple" => return Ok(Self::new(0xAA, 0x44, 0xFF)),
            _ => {}
        }

        if s.contains(',') {
            let parts: Vec<&str> = s.split(',').map(str::trim).collect();
            if parts.len() == 3 {
                let r = parts[0]
                    .parse::<u8>()
                    .map_err(|_| ColorParseError::Invalid(raw.to_string()))?;
                let g = parts[1]
                    .parse::<u8>()
                    .map_err(|_| ColorParseError::Invalid(raw.to_string()))?;
                let b = parts[2]
                    .parse::<u8>()
                    .map_err(|_| ColorParseError::Invalid(raw.to_string()))?;
                return Ok(Self::new(r, g, b));
            }
            return Err(ColorParseError::Invalid(raw.to_string()));
        }

        let hex = s.strip_prefix('#').unwrap_or(s);
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let r = u8::from_str_radix(&hex[0..2], 16)
                .map_err(|_| ColorParseError::Invalid(raw.to_string()))?;
            let g = u8::from_str_radix(&hex[2..4], 16)
                .map_err(|_| ColorParseError::Invalid(raw.to_string()))?;
            let b = u8::from_str_radix(&hex[4..6], 16)
                .map_err(|_| ColorParseError::Invalid(raw.to_string()))?;
            return Ok(Self::new(r, g, b));
        }

        Err(ColorParseError::Invalid(raw.to_string()))
    }
}

impl Serialize for RgbColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for RgbColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        RgbColor::from_str(&s).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_rgb_and_presets() {
        assert_eq!(
            "#FFD6AA".parse::<RgbColor>().unwrap(),
            RgbColor::new(0xFF, 0xD6, 0xAA)
        );
        assert_eq!("000000".parse::<RgbColor>().unwrap(), RgbColor::BLACK);
        assert_eq!("0,0,0".parse::<RgbColor>().unwrap(), RgbColor::BLACK);
        assert_eq!(
            "255, 128, 64".parse::<RgbColor>().unwrap(),
            RgbColor::new(255, 128, 64)
        );
        assert_eq!("off".parse::<RgbColor>().unwrap(), RgbColor::BLACK);
        assert_eq!(
            "warm-white".parse::<RgbColor>().unwrap(),
            RgbColor::WARM_WHITE
        );
        assert!("not-a-color".parse::<RgbColor>().is_err());
        assert!("#+12345".parse::<RgbColor>().is_err());
        assert!("#12345".parse::<RgbColor>().is_err());
        assert!("256,0,0".parse::<RgbColor>().is_err());
    }

    #[test]
    fn colorref_roundtrip() {
        let c = RgbColor::new(0x12, 0x34, 0x56);
        assert_eq!(c.to_colorref(), 0x0056_3412);
        assert_eq!(RgbColor::from_colorref(c.to_colorref()), c);
    }
}
