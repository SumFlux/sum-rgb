use anyhow::{bail, Result};
use std::{io, ptr};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
};

pub struct Lock(HANDLE);

impl Lock {
    pub fn acquire(name: &str, timeout: u32) -> Result<Self> {
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        unsafe {
            let handle = CreateMutexW(ptr::null(), 0, wide.as_ptr());
            if handle.is_null() {
                return Err(io::Error::last_os_error().into());
            }
            match WaitForSingleObject(handle, timeout) {
                WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self(handle)),
                status => {
                    let error = io::Error::last_os_error();
                    CloseHandle(handle);
                    if status == WAIT_TIMEOUT {
                        bail!("timed out waiting for {name}");
                    }
                    Err(error.into())
                }
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}
