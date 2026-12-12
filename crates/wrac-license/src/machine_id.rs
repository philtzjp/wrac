//! Machine identifier sent to the license server.
//!
//! The server receives only SHA-256 of the OS identifier as 64 hex characters, never
//! the identifier itself. Sources:
//! - macOS: `IOPlatformUUID` of the `IOPlatformExpertDevice` IOKit service, read
//!   in-process through IOKit so it also works where spawning `ioreg` is not allowed.
//! - Windows: `HKLM\SOFTWARE\Microsoft\Cryptography\MachineGuid`, read from the 64-bit
//!   registry view.
//! - Linux: `/etc/machine-id` (used for development and tests only).
//!
//! A failure is an error, never a substitute ID: a made-up ID would bind licenses to
//! values that may change on the next launch.

use sha2::{Digest, Sha256};

use crate::hex::encode_hex;
use crate::types::MachineIdError;

pub fn machine_id() -> Result<String, MachineIdError> {
    let identifier = platform::read_machine_identifier()?;
    hash_machine_identifier(&identifier)
}

fn hash_machine_identifier(identifier: &str) -> Result<String, MachineIdError> {
    let identifier = identifier.trim();
    if identifier.is_empty() {
        return Err(MachineIdError::Empty);
    }
    Ok(encode_hex(&Sha256::digest(identifier.as_bytes())))
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::{c_char, c_void};

    use crate::types::MachineIdError;

    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFAllocatorRef = *const c_void;
    type CFMutableDictionaryRef = *mut c_void;
    type IoObject = u32;

    const K_IO_MAIN_PORT_DEFAULT: u32 = 0;
    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const PLATFORM_UUID_BUFFER_LENGTH: usize = 128;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOServiceMatching(name: *const c_char) -> CFMutableDictionaryRef;
        fn IOServiceGetMatchingService(
            main_port: u32,
            matching: CFMutableDictionaryRef,
        ) -> IoObject;
        fn IORegistryEntryCreateCFProperty(
            entry: IoObject,
            key: CFStringRef,
            allocator: CFAllocatorRef,
            options: u32,
        ) -> CFTypeRef;
        fn IOObjectRelease(object: IoObject) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithCString(
            allocator: CFAllocatorRef,
            c_string: *const c_char,
            encoding: u32,
        ) -> CFStringRef;
        fn CFStringGetCString(
            string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: u32,
        ) -> u8;
        fn CFGetTypeID(value: CFTypeRef) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFRelease(value: CFTypeRef);
    }

    pub(super) fn read_machine_identifier() -> Result<String, MachineIdError> {
        // SAFETY: plain IOKit/CoreFoundation calls. Every object created here is released
        // exactly once; `IOServiceGetMatchingService` consumes the matching dictionary.
        unsafe {
            let matching = IOServiceMatching(c"IOPlatformExpertDevice".as_ptr());
            if matching.is_null() {
                return Err(MachineIdError::Unavailable(
                    "IOServiceMatching returned null".to_string(),
                ));
            }
            let service = IOServiceGetMatchingService(K_IO_MAIN_PORT_DEFAULT, matching);
            if service == 0 {
                return Err(MachineIdError::Unavailable(
                    "IOPlatformExpertDevice was not found".to_string(),
                ));
            }
            let key = CFStringCreateWithCString(
                std::ptr::null(),
                c"IOPlatformUUID".as_ptr(),
                K_CF_STRING_ENCODING_UTF8,
            );
            if key.is_null() {
                IOObjectRelease(service);
                return Err(MachineIdError::Unavailable(
                    "could not create the IOPlatformUUID key".to_string(),
                ));
            }
            let value = IORegistryEntryCreateCFProperty(service, key, std::ptr::null(), 0);
            CFRelease(key);
            IOObjectRelease(service);
            if value.is_null() {
                return Err(MachineIdError::Unavailable(
                    "IOPlatformUUID is missing".to_string(),
                ));
            }
            let result = if CFGetTypeID(value) == CFStringGetTypeID() {
                let mut buffer = [0 as c_char; PLATFORM_UUID_BUFFER_LENGTH];
                if CFStringGetCString(
                    value,
                    buffer.as_mut_ptr(),
                    PLATFORM_UUID_BUFFER_LENGTH as isize,
                    K_CF_STRING_ENCODING_UTF8,
                ) != 0
                {
                    std::ffi::CStr::from_ptr(buffer.as_ptr())
                        .to_str()
                        .map(str::to_string)
                        .map_err(|_| {
                            MachineIdError::Unavailable("IOPlatformUUID is not UTF-8".to_string())
                        })
                } else {
                    Err(MachineIdError::Unavailable(
                        "IOPlatformUUID could not be converted".to_string(),
                    ))
                }
            } else {
                Err(MachineIdError::Unavailable(
                    "IOPlatformUUID is not a string".to_string(),
                ))
            };
            CFRelease(value);
            result
        }
    }
}

#[cfg(windows)]
mod platform {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegGetValueW,
    };

    use crate::types::MachineIdError;

    const MACHINE_GUID_BUFFER_LENGTH: usize = 128;

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub(super) fn read_machine_identifier() -> Result<String, MachineIdError> {
        let subkey = wide("SOFTWARE\\Microsoft\\Cryptography");
        let value_name = wide("MachineGuid");
        let mut buffer = [0_u16; MACHINE_GUID_BUFFER_LENGTH];
        let mut buffer_bytes = (buffer.len() * std::mem::size_of::<u16>()) as u32;
        // SAFETY: the strings are NUL-terminated and the buffer size is given in bytes.
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                subkey.as_ptr(),
                value_name.as_ptr(),
                RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut buffer_bytes,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(MachineIdError::Unavailable(format!(
                "MachineGuid could not be read (error {status})"
            )));
        }
        let length = buffer
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(buffer.len());
        String::from_utf16(&buffer[..length])
            .map_err(|_| MachineIdError::Unavailable("MachineGuid is not UTF-16".to_string()))
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use crate::types::MachineIdError;

    pub(super) fn read_machine_identifier() -> Result<String, MachineIdError> {
        std::fs::read_to_string("/etc/machine-id")
            .map_err(|error| MachineIdError::Unavailable(error.to_string()))
    }
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
mod platform {
    use crate::types::MachineIdError;

    pub(super) fn read_machine_identifier() -> Result<String, MachineIdError> {
        Err(MachineIdError::UnsupportedPlatform)
    }
}

#[cfg(test)]
mod tests {
    use super::hash_machine_identifier;
    use crate::types::MachineIdError;

    #[test]
    fn hashes_to_64_lowercase_hex_characters() {
        let hashed = hash_machine_identifier(" 3F2504E0-4F89-11D3-9A0C-0305E82C3301\n")
            .expect("non-empty identifier");
        assert_eq!(hashed.len(), 64);
        assert!(
            hashed
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        );
        assert_eq!(
            hashed,
            hash_machine_identifier("3F2504E0-4F89-11D3-9A0C-0305E82C3301").expect("same id")
        );
    }

    #[test]
    fn rejects_an_empty_identifier() {
        assert_eq!(hash_machine_identifier("  \n"), Err(MachineIdError::Empty));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn reads_a_stable_machine_id_on_this_mac() {
        let first = super::machine_id().expect("IOPlatformUUID must be readable");
        let second = super::machine_id().expect("IOPlatformUUID must be readable");
        assert_eq!(first, second);
        assert_eq!(first.len(), 64);
    }
}
