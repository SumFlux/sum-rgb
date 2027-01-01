use super::{connector, pci_adapter, Target};
use std::{io, mem, ptr};
use windows_sys::Win32::{
    Devices::Display::*,
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_NOT_SUPPORTED, ERROR_SUCCESS},
    Graphics::Gdi::*,
};

fn active_paths() -> io::Result<Vec<DISPLAYCONFIG_PATH_INFO>> {
    // A hotplug can invalidate both sizes between calls. Retry a bounded
    // number of snapshots, never keep a polling loop alive.
    for _ in 0..3 {
        let (mut count, mut modes) = (0, 0);
        unsafe {
            let status = GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut count, &mut modes);
            if status != ERROR_SUCCESS {
                return Err(io::Error::from_raw_os_error(status as i32));
            }
            if count == 0 {
                return Ok(Vec::new());
            }
            let mut paths = vec![mem::zeroed(); count as usize];
            let mut buffer = vec![mem::zeroed(); modes as usize];
            let status = QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut count,
                paths.as_mut_ptr(),
                &mut modes,
                buffer.as_mut_ptr(),
                ptr::null_mut(),
            );
            if status == ERROR_INSUFFICIENT_BUFFER {
                continue;
            }
            if status != ERROR_SUCCESS {
                return Err(io::Error::from_raw_os_error(status as i32));
            }
            paths.truncate(count as usize);
            return Ok(paths);
        }
    }
    Err(io::Error::from_raw_os_error(
        ERROR_INSUFFICIENT_BUFFER as i32,
    ))
}

fn target_info(path: DISPLAYCONFIG_PATH_TARGET_INFO, verbose: bool) -> io::Result<Target> {
    let header = |kind, size: usize, id| DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: kind,
        size: size as u32,
        adapterId: path.adapterId,
        id,
    };
    // Each SDK packet starts with a header. Pass the size of the complete
    // packet, and query the target adapter (the source may be a render GPU).
    unsafe {
        let mut adapter: DISPLAYCONFIG_ADAPTER_NAME = mem::zeroed();
        adapter.header = header(
            DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
            mem::size_of_val(&adapter),
            0,
        );
        let status = DisplayConfigGetDeviceInfo(&mut adapter.header);
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        let mut name: DISPLAYCONFIG_TARGET_DEVICE_NAME = mem::zeroed();
        name.header = header(
            DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            mem::size_of_val(&name),
            path.id,
        );
        let status = DisplayConfigGetDeviceInfo(&mut name.header);
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        let mut base: DISPLAYCONFIG_TARGET_BASE_TYPE = mem::zeroed();
        base.header = header(
            DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_BASE_TYPE,
            mem::size_of_val(&base),
            path.id,
        );
        let base = match DisplayConfigGetDeviceInfo(&mut base.header) {
            0 => Some(base.baseOutputTechnology),
            code if code == ERROR_NOT_SUPPORTED as i32 => None,
            code => return Err(io::Error::from_raw_os_error(code)),
        };
        let forced = DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_BOOT
            | DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_PATH
            | DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_SYSTEM;
        let target = Target {
            output: path.outputTechnology,
            sink: name.outputTechnology,
            base,
            available: path.targetAvailable != 0,
            forced: path.statusFlags & forced != 0,
            monitor_path: name.monitorDevicePath[0] != 0,
            pci: pci_adapter(&String::from_utf16_lossy(&adapter.adapterDevicePath)),
        };
        if verbose {
            let flags = name.flags.Anonymous.value;
            println!("display {} {} base={} pci={} available={} forced={} monitor={} EDID={} nameFromEDID={}",
                if target.is_physical() { "physical" } else { "virtual/ignored" },
                technology(target.output), base.map_or("unknown", technology), target.pci,
                target.available, target.forced, target.monitor_path, flags & 4 != 0, flags & 1 != 0);
        }
        Ok(target)
    }
}

fn technology(value: i32) -> &'static str {
    match value {
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_WIRED => "IndirectWired",
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL => "IndirectVirtual",
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_MIRACAST => "Miracast",
        _ => connector(value).unwrap_or("Other"),
    }
}

pub fn has_physical() -> io::Result<bool> {
    let mut result = Ok(false);
    for path in active_paths()? {
        let output = path.targetInfo.outputTechnology;
        if connector(output).is_none() || path.targetInfo.targetAvailable == 0 {
            continue;
        }
        match target_info(path.targetInfo, false) {
            Ok(target) if target.is_physical() => return Ok(true),
            Ok(_) => (),
            Err(error) => result = Err(error),
        }
    }
    result
}

pub fn probe() {
    match active_paths() {
        Err(error) => eprintln!("display query failed: {error}"),
        Ok(paths) if paths.is_empty() => println!("display: no active paths in this session"),
        Ok(paths) => {
            for path in paths {
                if let Err(error) = target_info(path.targetInfo, true) {
                    eprintln!(
                        "display {} unavailable: {error}",
                        technology(path.targetInfo.outputTechnology)
                    );
                }
            }
        }
    }
}
