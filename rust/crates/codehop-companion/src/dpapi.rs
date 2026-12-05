//! Windows DPAPI (CryptProtectData / CryptUnprotectData) for the current user.
//!
//! This is the only module of the crate with `unsafe` code. The on-disk format of the secrets is what
//! `@azure/msal-node-extensions` (FilePersistenceWithDataProtection, used by the Node.js companion) writes: the raw
//! output of `CryptProtectData` over the UTF-8 text, scope CurrentUser, no optional entropy. Files written by the
//! Node.js companion therefore decrypt here unchanged, and the other way round.
#![allow(unsafe_code)]

use std::io;

#[cfg(windows)]
mod imp {
    use std::io;

    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    use windows::core::PCWSTR;

    /// Copies the bytes out of a blob that DPAPI allocated and frees it.
    ///
    /// SAFETY: `blob` must have been filled by a successful CryptProtectData/CryptUnprotectData call, so that
    /// `pbData` points to `cbData` readable bytes allocated with LocalAlloc (or is null with `cbData` 0).
    unsafe fn take(blob: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        if blob.pbData.is_null() {
            return Vec::new();
        }
        // SAFETY: see the function contract; the slice does not outlive this block.
        let out = unsafe { std::slice::from_raw_parts(blob.pbData, blob.cbData as usize) }.to_vec();
        // SAFETY: the buffer was allocated by DPAPI with LocalAlloc and is freed exactly once, here.
        unsafe {
            let _ = LocalFree(Some(HLOCAL(blob.pbData.cast())));
        }
        out
    }

    fn input(data: &[u8]) -> io::Result<CRYPT_INTEGER_BLOB> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(data.len())
                .map_err(|_| io::Error::other("data too large for DPAPI"))?,
            // DPAPI only reads the input blob; the cast to *mut is required by the struct definition.
            pbData: data.as_ptr().cast_mut(),
        })
    }

    pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
        let inp = input(data)?;
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: `inp` points to `data`, which lives for the whole call; `out` is a valid, writable blob that
        // DPAPI fills on success. No description, entropy, reserved pointer or prompt is passed.
        unsafe {
            CryptProtectData(
                &inp,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
        .map_err(|e| io::Error::other(e.message()))?;
        // SAFETY: `out` was filled by the successful call above.
        Ok(unsafe { take(out) })
    }

    pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
        let inp = input(data)?;
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: as in `protect`; the description output pointer is not requested.
        unsafe {
            CryptUnprotectData(
                &inp,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
        .map_err(|e| io::Error::other(e.message()))?;
        // SAFETY: `out` was filled by the successful call above.
        Ok(unsafe { take(out) })
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;

    pub fn protect(_: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "DPAPI is only available on Windows",
        ))
    }

    pub fn unprotect(_: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "DPAPI is only available on Windows",
        ))
    }
}

/// Encrypts for the current Windows user.
pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
    imp::protect(data)
}

/// Decrypts data protected for the current Windows user.
pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
    imp::unprotect(data)
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn round_trip() {
        let secret = "{\"gmailAppPassword\":\"abcdefghijklmnop\"}".as_bytes();
        let enc = super::protect(secret).unwrap();
        assert_ne!(enc.as_slice(), secret);
        // A DPAPI blob starts with version 1 and the DPAPI provider GUID df9d8cd0-1501-11d1-8c7a-00c04fc297eb
        assert_eq!(&enc[..8], &[1, 0, 0, 0, 0xd0, 0x8c, 0x9d, 0xdf]);
        assert_eq!(super::unprotect(&enc).unwrap(), secret);
        assert!(super::unprotect(b"not a dpapi blob").is_err());
        assert_eq!(
            super::unprotect(&super::protect(b"").unwrap()).unwrap(),
            b""
        );
    }
}
