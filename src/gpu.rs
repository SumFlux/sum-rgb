use anyhow::{ensure, Context, Result};
use libloading::os::windows::Library;
use std::{ffi::c_void, mem, ptr};
use windows_sys::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32;

type Handle = *mut c_void;
type Query = unsafe extern "C" fn(u32) -> *const c_void;
type Init = unsafe extern "C" fn() -> i32;
type Enumerate = unsafe extern "C" fn(*mut Handle, *mut u32) -> i32;
type Identify = unsafe extern "C" fn(Handle, *mut u32, *mut u32, *mut u32, *mut u32) -> i32;
type Transfer = unsafe extern "C" fn(Handle, *mut I2c, *mut u32) -> i32;

#[repr(C)]
struct I2c {
    version: u32,
    display: u32,
    ddc: u8,
    address: u8,
    register: *mut u8,
    register_len: u32,
    data: *mut u8,
    len: u32,
    speed: u32,
    khz: u32,
    port: u8,
    port_set: u32,
}

fn transfer(f: Transfer, gpu: Handle, data: &mut [u8]) -> Result<()> {
    let mut request = I2c {
        version: (3 << 16) | mem::size_of::<I2c>() as u32,
        display: 0,
        ddc: 0,
        address: 0x61 << 1,
        register: ptr::null_mut(),
        register_len: 0,
        data: data.as_mut_ptr(),
        len: data.len() as u32,
        speed: 0xffff,
        khz: 0,
        port: 1,
        port_set: 1,
    };
    let mut reserved = 0;
    let status = unsafe { f(gpu, &mut request, &mut reserved) };
    ensure!(
        status == 0 && request.len as usize == data.len(),
        "NVAPI I2C 0x61 status={status}, bytes={}",
        request.len
    );
    Ok(())
}

pub struct Gpu {
    pub firmware: &'static str,
    handle: Handle,
    write: Transfer,
    unload: Init,
    _dll: Library,
}

impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            (self.unload)();
        }
    }
}

impl Gpu {
    pub fn apply(&self, color: crate::color::RgbColor) -> Result<()> {
        transfer(
            self.write,
            self.handle,
            &mut crate::protocol::gpu_frame(color),
        )
    }
}

pub enum Probe<T = Gpu> {
    Found(T),
    Absent(String),
}

// Before PCI identification NVAPI is optional. Once a card matches, any
// ambiguity or communication failure must abort the lighting command.
fn probe_matches<T>(
    handles: &[Handle],
    handshake: impl FnOnce(Handle) -> Result<T>,
) -> Result<Probe<T>> {
    match handles {
        [] => Ok(Probe::Absent("no matching Colorful 4070".into())),
        [gpu] => handshake(*gpu).map(Probe::Found),
        _ => anyhow::bail!("multiple matching GPUs"),
    }
}

fn candidates() -> Result<(Gpu, Transfer, Vec<Handle>)> {
    // SAFETY: x64 NVAPI dispatch IDs use the associated C ABI function types.
    // No symbol or physical GPU handle escapes the library lifetime.
    unsafe {
        let dll = Library::load_with_flags("nvapi64.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let query = *dll.get::<Query>(b"nvapi_QueryInterface")?;
        let get = |id| {
            let p = query(id);
            ensure!(!p.is_null(), "missing NVAPI entry {id:#x}");
            Ok::<_, anyhow::Error>(p)
        };
        let init = mem::transmute::<*const c_void, Init>(get(0x0150e828)?);
        let unload = mem::transmute::<*const c_void, Init>(get(0xd22bdd7e)?);
        let enumerate = mem::transmute::<*const c_void, Enumerate>(get(0xe5ac921f)?);
        let identify = mem::transmute::<*const c_void, Identify>(get(0x2ddfb66e)?);
        let read = mem::transmute::<*const c_void, Transfer>(get(0x4d7b0709)?);
        let write = mem::transmute::<*const c_void, Transfer>(get(0x283ac65a)?);
        ensure!(init() == 0, "NVAPI initialization failed");
        let device = Gpu {
            firmware: "",
            handle: ptr::null_mut(),
            write,
            unload,
            _dll: dll,
        };
        let mut handles = [ptr::null_mut(); 64];
        let mut count = 0;
        ensure!(
            enumerate(handles.as_mut_ptr(), &mut count) == 0,
            "GPU enumeration failed"
        );
        let mut matches = Vec::new();
        for gpu in handles.into_iter().take(count as usize) {
            let (mut pci, mut sub, mut rev, mut ext) = (0, 0, 0, 0);
            if identify(gpu, &mut pci, &mut sub, &mut rev, &mut ext) != 0 {
                continue;
            }
            if pci != 0x278610de || sub != 0x15617377 {
                continue;
            }
            matches.push(gpu);
        }
        Ok((device, read, matches))
    }
}

pub fn probe() -> Result<Probe> {
    let (mut device, read, matches) = match candidates() {
        Ok(found) => found,
        Err(error) => return Ok(Probe::Absent(format!("{error:#}"))),
    };
    probe_matches(&matches, |gpu| {
        transfer(device.write, gpu, &mut [0xaa, 0xef, 0x81, 0x02, 0x1c, 0x02])
            .context("Colorful identity request")?;
        let mut reply = [0; 64];
        std::thread::sleep(std::time::Duration::from_millis(30));
        transfer(read, gpu, &mut reply)?;
        device.firmware = firmware_name(&reply[..8])
            .with_context(|| format!("unknown Colorful firmware response {:02x?}", &reply[..8]))?;
        device.handle = gpu;
        Ok(device)
    })
}

fn firmware_name(reply: &[u8]) -> Option<&'static str> {
    match reply {
        [0xaa, 0xef, 0x81, 0x01, 0x0a, 0xb0, 0xd5, 0x02] => Some("B00A"),
        [0xaa, 0xef, 0x81, 0x02, 0x01, 0x55, 0x72, 0x02] => Some("5501"),
        _ => None,
    }
}

#[test]
fn only_absent_cards_can_be_skipped() {
    let handle = ptr::null_mut();
    let unexpected = |_| -> Result<()> { panic!("unexpected handshake") };
    assert!(matches!(
        probe_matches(&[], unexpected),
        Ok(Probe::Absent(_))
    ));
    assert!(probe_matches(&[handle, handle], unexpected).is_err());
    assert!(matches!(
        probe_matches(&[handle], |_| Ok(42)),
        Ok(Probe::Found(42))
    ));
    let failed = probe_matches::<()>(&[handle], |_| anyhow::bail!("identity request failed"));
    assert_eq!(failed.err().unwrap().to_string(), "identity request failed");
}

#[test]
fn identifies_supported_firmware_responses() {
    assert_eq!(
        firmware_name(&[0xaa, 0xef, 0x81, 0x01, 0x0a, 0xb0, 0xd5, 0x02]),
        Some("B00A")
    );
    assert_eq!(
        firmware_name(&[0xaa, 0xef, 0x81, 0x02, 0x01, 0x55, 0x72, 0x02]),
        Some("5501")
    );
    assert_eq!(firmware_name(&[0; 8]), None);
}
