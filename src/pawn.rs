use crate::lock::Lock;
use anyhow::{ensure, Context, Result};
use libloading::Library;
use std::{env, fs, path::PathBuf, ptr};
use windows_sys::Win32::Foundation::HANDLE;

type Open = unsafe extern "system" fn(*mut HANDLE) -> i32;
type Load = unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32;
type Execute = unsafe extern "system" fn(
    HANDLE,
    *const u8,
    *const u64,
    usize,
    *mut u64,
    usize,
    *mut usize,
) -> i32;
type Close = unsafe extern "system" fn(HANDLE) -> i32;

// Keep both mutexes through module initialization, all paired pointer/data
// transactions and executor teardown. Drop the library after pawnio_close.
pub struct Bus {
    handle: HANDLE,
    execute: Execute,
    close: Close,
    _library: Library,
    _pci: Lock,
    _smbus: Lock,
}

fn check(hr: i32, operation: &str) -> Result<()> {
    ensure!(
        hr as u32 != 0x80070005,
        "PawnIO {operation}: access denied, run as administrator"
    );
    ensure!(hr >= 0, "PawnIO {operation}: HRESULT {hr:#010x}");
    Ok(())
}

impl Bus {
    pub fn open() -> Result<Self> {
        let dll = PathBuf::from(env::var_os("ProgramFiles").context("missing ProgramFiles")?)
            .join(r"PawnIO\PawnIOLib.dll");
        let module = env::current_exe()?.with_file_name("SmbusI801.bin");
        let blob = fs::read(module).context("install signed SmbusI801.bin next to sum-rgb.exe")?;
        // SAFETY: These signatures and buffer units follow PawnIOLib.h. All
        // symbols stay mapped for the lifetime of the executor.
        unsafe {
            let library = Library::new(dll).context("install PawnIO x64")?;
            let open = *library.get::<Open>(b"pawnio_open")?;
            let load = *library.get::<Load>(b"pawnio_load")?;
            let execute = *library.get::<Execute>(b"pawnio_execute")?;
            let close = *library.get::<Close>(b"pawnio_close")?;
            let smbus = Lock::acquire(r"Global\Access_SMBUS.HTP.Method", 3000)?;
            let pci = Lock::acquire(r"Global\Access_PCI", 3000)?;
            let mut handle = ptr::null_mut();
            check(open(&mut handle), "open")?;
            let bus = Self {
                handle,
                execute,
                close,
                _library: library,
                _pci: pci,
                _smbus: smbus,
            };
            check(load(handle, blob.as_ptr(), blob.len()), "load SmbusI801")?;
            Ok(bus)
        }
    }

    fn transfer(&self, input: &[u64], output: &mut [u64]) -> Result<()> {
        let mut count = 0;
        let hr = unsafe {
            (self.execute)(
                self.handle,
                c"ioctl_smbus_xfer".as_ptr().cast(),
                input.as_ptr(),
                input.len(),
                output.as_mut_ptr(),
                output.len(),
                &mut count,
            )
        };
        check(hr, "SMBus transfer")?;
        ensure!(
            count == output.len(),
            "unexpected SMBus output size {count}"
        );
        Ok(())
    }

    pub fn byte(&self, address: u8, command: u8) -> Result<u8> {
        let mut out = [0];
        self.transfer(&[address.into(), 1, command.into(), 2], &mut out)?;
        Ok(out[0].try_into()?)
    }

    fn select(&self, address: u8, register: u16) -> Result<()> {
        self.transfer(
            &[address.into(), 0, 0, 3, register.swap_bytes().into()],
            &mut [],
        )
    }

    pub fn read(&self, address: u8, register: u16) -> Result<u8> {
        self.select(address, register)?;
        self.byte(address, 0x81)
    }

    pub fn write(&self, address: u8, register: u16, value: u8) -> Result<()> {
        self.select(address, register)?;
        self.transfer(&[address.into(), 0, 1, 2, value.into()], &mut [])
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        unsafe {
            (self.close)(self.handle);
        }
    }
}
