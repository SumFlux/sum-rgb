use anyhow::{ensure, Context, Result};
use hidapi::{HidApi, HidDevice};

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

fn query(device: &HidDevice, command: u8) -> Result<[u8; 65]> {
    send(device, &[0xec, command])?;
    let mut reply = [0; 65];
    let size = device.read_timeout(&mut reply, 500)?;
    ensure!(
        size >= 64 && reply[0] == 0xec && reply[1] == command & 0x7f,
        "invalid Aura reply for {command:#x}: {size} bytes {:02x?}",
        &reply[..6]
    );
    Ok(reply)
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
        let version = query(&device, 0x82)?;
        let firmware = std::str::from_utf8(&version[2..18])?
            .trim_end_matches('\0')
            .to_owned();
        let config = query(&device, 0xb0)?;
        let fixed = config[4 + 0x1b];
        let argb = config[6];
        let mut channels = Vec::new();
        for index in 0..16 {
            send(&device, &[0xec, 0x31, index])?;
            let reply = query(&device, 0xb1)?;
            ensure!(reply[2] == index, "Aura channel mismatch");
            if reply[3] == 0 {
                break;
            }
            channels.push(reply[3]);
        }
        ensure!(
            firmware.starts_with("AULA3-AR32-"),
            "unsupported Aura firmware {firmware}"
        );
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
