use crate::{color::RgbColor, pawn::Bus, protocol::ene_frame};
use anyhow::{ensure, Result};

pub struct Dimm {
    pub id: String,
    pub count: u8,
    address: u8,
}

impl Dimm {
    pub fn identify(bus: &Bus, address: u8) -> Result<Self> {
        for i in 0..16 {
            ensure!(bus.byte(address, 0xa0 + i)? == i, "ENE signature mismatch");
        }
        let read_string = |start: u16| -> Result<[u8; 16]> {
            let mut data = [0; 16];
            for (offset, b) in data.iter_mut().enumerate() {
                *b = bus.read(address, start + offset as u16)?;
            }
            Ok(data)
        };
        ensure!(
            !read_string(0x1030)?.starts_with(b"Micron"),
            "unsupported Micron module"
        );
        ensure!(
            &read_string(0x1000)? == b"AUDA0-E6K5-0101\0",
            "unknown ENE firmware"
        );
        let count = bus.read(address, 0x1c02)?;
        ensure!(
            (1..=10).contains(&count),
            "unexpected ENE LED count {count}"
        );
        Ok(Self {
            id: format!("ram.{address:#04x}"),
            count,
            address,
        })
    }

    pub fn state(&self, bus: &Bus) -> Result<String> {
        let read = |reg| bus.read(self.address, reg);
        let first = RgbColor::new(read(0x8160)?, read(0x8162)?, read(0x8161)?);
        Ok(format!(
            "direct={} mode={} effect[0]={first}",
            read(0x8020)?,
            read(0x8021)?
        ))
    }

    pub fn apply(&self, bus: &Bus, color: RgbColor) -> Result<()> {
        let writes = ene_frame(self.count, color)?;
        for &(register, value) in &writes {
            bus.write(self.address, register, value)?;
        }
        // Apply is a command, not a retained value. Check only the volatile state.
        for &(register, value) in &writes[..writes.len() - 1] {
            let actual = bus.read(self.address, register)?;
            ensure!(
                actual == value,
                "{} register {register:#x} expected {value}, got {actual}",
                self.id
            );
        }
        Ok(())
    }
}
