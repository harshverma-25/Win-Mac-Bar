//! Minimal safe Windows DPAPI wrapper (`crypt32.dll`) for user-scoped local encryption.
//! Zero new Cargo crates; blobs can only be decrypted by the same Windows user account.

use std::ptr;

#[repr(C)]
struct DataBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        p_data_in: *const DataBlob,
        sz_data_descr: *const u16,
        p_optional_entropy: *const DataBlob,
        pv_reserved: *mut core::ffi::c_void,
        p_prompt_struct: *mut core::ffi::c_void,
        dw_flags: u32,
        p_data_out: *mut DataBlob,
    ) -> i32;

    fn CryptUnprotectData(
        p_data_in: *const DataBlob,
        ppsz_data_descr: *mut *mut u16,
        p_optional_entropy: *const DataBlob,
        pv_reserved: *mut core::ffi::c_void,
        p_prompt_struct: *mut core::ffi::c_void,
        dw_flags: u32,
        p_data_out: *mut DataBlob,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(h_mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
}

/// Encrypts `plain` with Windows DPAPI bound to the current user account.
pub fn protect_bytes(plain: &[u8]) -> Option<Vec<u8>> {
    let input = DataBlob {
        cb_data: u32::try_from(plain.len()).ok()?,
        pb_data: plain.as_ptr() as *mut u8,
    };
    let mut output = DataBlob {
        cb_data: 0,
        pb_data: ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &input,
            ptr::null(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 || output.pb_data.is_null() {
        return None;
    }
    let slice = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) };
    let owned = slice.to_vec();
    unsafe {
        let _ = LocalFree(output.pb_data.cast());
    }
    Some(owned)
}

/// Decrypts a DPAPI blob produced for the current Windows user account.
pub fn unprotect_bytes(cipher: &[u8]) -> Option<Vec<u8>> {
    if cipher.is_empty() {
        return None;
    }
    let input = DataBlob {
        cb_data: u32::try_from(cipher.len()).ok()?,
        pb_data: cipher.as_ptr() as *mut u8,
    };
    let mut output = DataBlob {
        cb_data: 0,
        pb_data: ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            ptr::null_mut(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 || output.pb_data.is_null() {
        return None;
    }
    let slice = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) };
    let owned = slice.to_vec();
    unsafe {
        let _ = LocalFree(output.pb_data.cast());
    }
    Some(owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_round_trips_and_rejects_corrupt_data() {
        let secret = b"WinBar encrypted clipboard test \xf0\x9f\x94\x92";
        let enc = protect_bytes(secret).expect("CryptProtectData should succeed");
        assert_ne!(&enc[..], secret);
        let dec = unprotect_bytes(&enc).expect("CryptUnprotectData should succeed");
        assert_eq!(&dec[..], secret);
        assert!(unprotect_bytes(b"not-a-valid-dpapi-blob").is_none());
    }
}
