use crate::color::RgbColor;
use anyhow::{ensure, Result};

pub struct Channel {
    pub id: String,
    pub effect: u8,
    slot: usize,
}

// The HID effect selector and the RGB mask slot are separate namespaces.
pub fn channels(fixed: u8, argb: u8, descriptors: &[u8]) -> Result<Vec<Channel>> {
    let count = usize::from(fixed) + usize::from(argb);
    ensure!(
        (1..=16).contains(&count) && descriptors.len() == count,
        "unsupported Aura channel count"
    );
    let mut next_fixed = 0;
    let mut seen = 0u16;
    let mut result = Vec::new();
    for (effect, &kind) in descriptors.iter().enumerate() {
        let index = kind & 15;
        let (id, slot) = match kind >> 4 {
            1 if next_fixed < fixed => {
                next_fixed += 1;
                (format!("mb.fixed{next_fixed}"), next_fixed - 1)
            }
            2 if index < argb => (format!("mb.argb{}", index + 1), fixed + index),
            _ => anyhow::bail!("unsupported Aura channel {kind:#04x}"),
        };
        ensure!(seen & (1 << slot) == 0, "duplicate Aura channel");
        seen |= 1 << slot;
        result.push(Channel {
            id,
            effect: effect as u8,
            slot: slot.into(),
        });
    }
    Ok(result)
}

impl Channel {
    pub fn reports(&self, c: RgbColor) -> ([u8; 6], [u8; 65]) {
        let mode = [0xec, 0x35, self.effect, 0, 0, u8::from(!c.is_black())];
        let mut rgb = [0; 65];
        rgb[..2].copy_from_slice(&[0xec, 0x36]);
        rgb[2..4].copy_from_slice(&(1u16 << self.slot).to_be_bytes());
        let start = 5 + 3 * self.slot;
        rgb[start..start + 3].copy_from_slice(&[c.r, c.g, c.b]);
        (mode, rgb)
    }
}

pub fn ene_frame(count: u8, c: RgbColor) -> Result<Vec<(u16, u8)>> {
    ensure!(
        (1..=10).contains(&count),
        "invalid ENE v2 LED count {count}"
    );
    let mut writes = Vec::new();
    for led in 0..u16::from(count) {
        let base = 0x8160 + 3 * led;
        writes.extend([(base, c.r), (base + 1, c.b), (base + 2, c.g)]);
    }
    writes.extend([(0x8021, u8::from(!c.is_black())), (0x8020, 0), (0x80a0, 1)]);
    Ok(writes)
}

pub fn gpu_frame(c: RgbColor) -> Vec<u8> {
    // The V2 controller accepts 38 consecutive RGB triplets in one frame.
    let mut bytes = vec![0xaa, 0xef, 0x01, 0x04, 0x88, 0x26];
    for _ in 0..38 {
        bytes.extend([c.r, c.g, c.b]);
    }
    let sum: u16 = bytes.iter().map(|&v| u16::from(v)).sum();
    bytes.extend(sum.to_le_bytes());
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aura_reordered_slots() {
        let layout = channels(2, 3, &[0x22, 0x10, 0x10, 0x20, 0x21]).unwrap();
        let (mode, colors) = layout[0].reports(RgbColor::new(1, 2, 3));
        assert_eq!(layout[0].id, "mb.argb3");
        assert_eq!(mode, [0xec, 0x35, 0, 0, 0, 1]);
        assert_eq!(&colors[2..4], &[0, 16]);
        assert_eq!(&colors[17..20], &[1, 2, 3]);
        assert_eq!(layout[2].reports(RgbColor::BLACK).0[5], 0);
        assert!(channels(0, 2, &[0x20, 0x20]).is_err());
        assert!(channels(255, 2, &[]).is_err());
    }
    #[test]
    fn ene_volatile_only() {
        let writes = ene_frame(8, RgbColor::new(1, 2, 3)).unwrap();
        assert_eq!(&writes[..3], &[(0x8160, 1), (0x8161, 3), (0x8162, 2)]);
        assert_eq!(&writes[24..], &[(0x8021, 1), (0x8020, 0), (0x80a0, 1)]);
        assert!(writes[..24]
            .iter()
            .all(|(reg, _)| (0x8160..0x8178).contains(reg)));
        assert!(ene_frame(11, RgbColor::BLACK).is_err());
    }
    #[test]
    fn gpu_v2_frame_has_38_rgb_leds_and_checksum() {
        let off = gpu_frame(RgbColor::BLACK);
        assert_eq!(off.len(), 122);
        assert_eq!(&off[..6], &[0xaa, 0xef, 0x01, 0x04, 0x88, 0x26]);
        assert!(off[6..120].iter().all(|byte| *byte == 0));
        assert_eq!(u16::from_le_bytes([off[120], off[121]]), 0x024c);

        let color = gpu_frame(RgbColor::new(1, 2, 3));
        assert_eq!(color.len(), 122);
        assert_eq!(&color[6..12], &[1, 2, 3, 1, 2, 3]);
        assert_eq!(u16::from_le_bytes([color[120], color[121]]), 0x0330);
    }
}
