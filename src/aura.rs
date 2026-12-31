use anyhow::{bail, ensure, Context, Result};
use hidapi::{HidApi, HidDevice};
use std::time::{Duration, Instant};

pub struct Board {
    device: HidDevice,
    pub channels: Vec<crate::protocol::Channel>,
    pub firmware: String,
}

fn send(device: &HidDevice, bytes: &[u8]) -> Result<()> {
    let mut packet = [0; 65];
    packet[..bytes.len()].copy_from_slice(bytes);
    ensure!(
        device.write(&packet)? == packet.len(),
        "short Aura HID write"
    );
    Ok(())
}

fn matches_reply(reply: &[u8], command: u8, channel: Option<u8>) -> bool {
    reply.len() >= 64
        && reply[0] == 0xec
        && reply[1] == (command & 0x7f)
        && channel.is_none_or(|index| reply[2] == index)
}

fn query(device: &HidDevice, command: u8, channel: Option<u8>) -> Result<[u8; 65]> {
    send(device, &[0xec, command])?;
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut last = [0; 6];
    let mut last_size = 0;
    loop {
        let left_ms = deadline
            .saturating_duration_since(Instant::now())
            .as_millis() as i32;
        if left_ms == 0 {
            break;
        }
        let mut reply = [0; 65];
        let size = device.read_timeout(&mut reply, left_ms)?;
        if size == 0 {
            break;
        }
        if matches_reply(&reply[..size], command, channel) {
            return Ok(reply);
        }
        last_size = size;
        last.copy_from_slice(&reply[..6]);
    }
    bail!(
        "Aura timeout for {command:#x} channel {channel:?}, last: {last_size} bytes {:02x?}",
        &last[..last_size.min(6)]
    )
}

#[test]
fn ignore_unrelated_aura_reports() {
    let mut frame = [0; 64];
    frame[..3].copy_from_slice(&[0xec, 0x31, 2]);
    assert!(matches_reply(&frame, 0xb1, Some(2)));
    assert!(!matches_reply(&frame, 0xb1, Some(1)));
    assert!(!matches_reply(&frame[..63], 0xb1, Some(2)));
    assert!(!matches_reply(&frame, 0x82, None));
    frame[1] = 0x02;
    assert!(matches_reply(&frame, 0x82, None));
    frame[0] = 0;
    assert!(!matches_reply(&frame, 0x82, None));
}

impl Board {
    pub fn open() -> Result<Self> {
        let api = HidApi::new()?;
        let mut devices = api.device_list().filter(|d| {
            d.vendor_id() == 0x0b05
                && d.product_id() == 0x19af
                && d.usage_page() == 0xff72
                && d.usage() == 0xa1
        });
        let info = devices
            .next()
            .context("ASUS Aura motherboard HID not found")?;
        ensure!(
            devices.next().is_none(),
            "multiple matching Aura controllers"
        );
        let device = info.open_device(&api)?;
        let version = query(&device, 0x82, None)?;
        let firmware = std::str::from_utf8(&version[2..18])?
            .trim_end_matches('\0')
            .to_owned();
        ensure!(
            firmware.starts_with("AULA3-AR32-"),
            "unsupported Aura firmware {firmware}"
        );
        let config = query(&device, 0xb0, None)?;
        let fixed = config[4 + 0x1b];
        let argb = config[6];
        let mut channels = Vec::new();
        for index in 0..16 {
            send(&device, &[0xec, 0x31, index])?;
            let reply = query(&device, 0xb1, Some(index))?;
            if reply[3] == 0 {
                break;
            }
            channels.push(reply[3]);
        }
        let channels = crate::protocol::channels(fixed, argb, &channels)?;
        Ok(Self {
            device,
            channels,
            firmware,
        })
    }

    pub fn apply(
        &self,
        config: &crate::config::Config,
        command: &crate::cli::Command,
    ) -> Result<()> {
        // Enter Gen1 before addressing the individual header slots.
        send(&self.device, &[0xec, 0x52, 0x53, 0, 1])?;
        self.device.read_timeout(&mut [0; 65], 100)?;
        std::thread::sleep(std::time::Duration::from_millis(50));
        for channel in &self.channels {
            if !command.selects(&channel.id) {
                continue;
            }
            let (mode, colors) = channel.reports(config.effective(&channel.id));
            send(&self.device, &mode)?;
            send(&self.device, &colors)?;
        }
        Ok(())
    }
}
