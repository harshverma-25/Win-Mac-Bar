//! Zero-dependency Windows CNG (`bcrypt.dll`) SHA-256 hashing & ECDSA P-256 signature verification.
//!
//! Strictly read-only, uses built-in Windows cryptographic primitives (0 new crates, $0 cost).

use std::ffi::c_void;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Embedded public key file maintained by `scripts/sign-update.ps1 -GenerateKey`.
pub const EMBEDDED_PUBLIC_KEY_RAW: &str = include_str!("../../../../res/update-key.txt");

/// Canonical v1 text signed by `scripts/sign-update.ps1` (kept for legacy v3.0.x compatibility).
pub fn manifest_signed_text(version: &str, size: u64, sha256_hex: &str, url: &str) -> String {
    format!(
        "winbar-v3\n{}\n{}\n{}\n{}",
        version.trim().trim_start_matches(['v', 'V']),
        size,
        sha256_hex.trim().to_ascii_lowercase(),
        url.trim()
    )
}

/// Canonical v2 text covering BOTH installer and standalone executable URLs, sizes, and SHA-256 digests.
pub fn manifest_signed_text_v2(
    version: &str,
    size: u64,
    sha256_hex: &str,
    url: &str,
    portable_size: u64,
    portable_sha256_hex: &str,
    portable_url: &str,
) -> String {
    format!(
        "infinity-bar-v2\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
        version.trim().trim_start_matches(['v', 'V']),
        size,
        sha256_hex.trim().to_ascii_lowercase(),
        url.trim(),
        portable_size,
        portable_sha256_hex.trim().to_ascii_lowercase(),
        portable_url.trim()
    )
}

/// Extracts the base64 key line from `res/update-key.txt`, returning `None` if unconfigured.
/// Strips any leading UTF-8 BOM (`\u{feff}`) written by Windows PowerShell `Set-Content -Encoding UTF8`.
pub fn embedded_public_key_b64() -> Option<&'static str> {
    EMBEDDED_PUBLIC_KEY_RAW
        .strip_prefix('\u{feff}')
        .unwrap_or(EMBEDDED_PUBLIC_KEY_RAW)
        .lines()
        .map(|l| l.trim_start_matches('\u{feff}').trim())
        .find(|l| !l.is_empty() && !l.starts_with('#'))
}

/// Computes lowercase hex SHA-256 of an in-memory byte slice using Windows CNG (`bcrypt.dll`).
#[cfg(test)]
pub fn sha256_bytes(data: &[u8]) -> Result<String, String> {
    let mut hash = [0u8; 32];
    cng_sha256_into(data, &mut hash)?;
    Ok(to_hex_lower(&hash))
}

/// Computes lowercase hex SHA-256 of a file using streaming 64 KB reads and Windows CNG.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("Failed to open file for SHA-256: {e}"))?;
    let mut alg: *mut c_void = std::ptr::null_mut();
    let mut hash_h: *mut c_void = std::ptr::null_mut();
    let alg_name = wide_z("SHA256");

    let st =
        unsafe { BCryptOpenAlgorithmProvider(&mut alg, alg_name.as_ptr(), std::ptr::null(), 0) };
    if st != 0 {
        return Err(format!("BCryptOpenAlgorithmProvider failed: 0x{st:08x}"));
    }
    let st = unsafe {
        BCryptCreateHash(
            alg,
            &mut hash_h,
            std::ptr::null_mut(),
            0,
            std::ptr::null(),
            0,
            0,
        )
    };
    if st != 0 {
        unsafe {
            let _ = BCryptCloseAlgorithmProvider(alg, 0);
        }
        return Err(format!("BCryptCreateHash failed: 0x{st:08x}"));
    }

    let mut buf = [0u8; 64 * 1024];
    let mut read_err = None;
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let st = unsafe { BCryptHashData(hash_h, buf.as_ptr(), n as u32, 0) };
                if st != 0 {
                    read_err = Some(format!("BCryptHashData failed: 0x{st:08x}"));
                    break;
                }
            }
            Err(e) => {
                read_err = Some(format!("Read error during SHA-256: {e}"));
                break;
            }
        }
    }

    let mut digest = [0u8; 32];
    let finish_st = if read_err.is_none() {
        unsafe { BCryptFinishHash(hash_h, digest.as_mut_ptr(), 32, 0) }
    } else {
        0
    };
    unsafe {
        let _ = BCryptDestroyHash(hash_h);
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
    }
    if let Some(e) = read_err {
        return Err(e);
    }
    if finish_st != 0 {
        return Err(format!("BCryptFinishHash failed: 0x{finish_st:08x}"));
    }
    Ok(to_hex_lower(&digest))
}

/// Verifies a raw 64-byte IEEE P1363 `(r || s)` ECDSA P-256 signature encoded as base64
/// over `message` against a base64 public key (`64` bytes `X||Y` or `65` bytes `0x04||X||Y`).
pub fn verify_ecdsa_p256(pubkey_b64: &str, message: &[u8], sig_b64: &str) -> Result<(), String> {
    let pub_raw = crate::media::ytdlp_worker::decode_base64(pubkey_b64.trim())
        .ok_or_else(|| "Invalid base64 public key".to_owned())?;
    let xy = match pub_raw.as_slice() {
        b if b.len() == 64 => b,
        b if b.len() == 65 && b[0] == 0x04 => &b[1..],
        _ => {
            return Err(format!(
                "ECDSA P-256 public key must be 64 or 65 bytes (got {})",
                pub_raw.len()
            ));
        }
    };
    let sig = crate::media::ytdlp_worker::decode_base64(sig_b64.trim())
        .ok_or_else(|| "Invalid base64 signature".to_owned())?;
    if sig.len() != 64 {
        return Err(format!(
            "ECDSA P-256 signature must be 64 raw r||s bytes (got {})",
            sig.len()
        ));
    }

    let mut hash = [0u8; 32];
    cng_sha256_into(message, &mut hash)?;

    // Build CNG BCRYPT_ECCPUBLIC_BLOB header: dwMagic = BCRYPT_ECDSA_PUBLIC_P256_MAGIC (0x31534345), cbKey = 32.
    let mut blob = Vec::with_capacity(8 + 64);
    blob.extend_from_slice(&0x3153_4345u32.to_le_bytes());
    blob.extend_from_slice(&32u32.to_le_bytes());
    blob.extend_from_slice(xy);

    let alg_name = wide_z("ECDSA_P256");
    let blob_type = wide_z("ECCPUBLICBLOB");
    let mut alg: *mut c_void = std::ptr::null_mut();
    let mut key: *mut c_void = std::ptr::null_mut();

    let st =
        unsafe { BCryptOpenAlgorithmProvider(&mut alg, alg_name.as_ptr(), std::ptr::null(), 0) };
    if st != 0 {
        return Err(format!(
            "BCryptOpenAlgorithmProvider(ECDSA_P256) failed: 0x{st:08x}"
        ));
    }
    let st = unsafe {
        BCryptImportKeyPair(
            alg,
            std::ptr::null_mut(),
            blob_type.as_ptr(),
            &mut key,
            blob.as_ptr(),
            blob.len() as u32,
            0,
        )
    };
    if st != 0 {
        unsafe {
            let _ = BCryptCloseAlgorithmProvider(alg, 0);
        }
        return Err(format!("BCryptImportKeyPair failed: 0x{st:08x}"));
    }

    let verify_st = unsafe {
        BCryptVerifySignature(
            key,
            std::ptr::null(),
            hash.as_ptr(),
            hash.len() as u32,
            sig.as_ptr(),
            sig.len() as u32,
            0,
        )
    };
    unsafe {
        let _ = BCryptDestroyKey(key);
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
    }
    if verify_st != 0 {
        return Err("Manifest signature verification failed (untrusted update)".to_owned());
    }
    Ok(())
}

/// Verifies `message` using the embedded public key from `res/update-key.txt`.
pub fn verify_with_embedded_key(message: &[u8], sig_b64: &str) -> Result<(), String> {
    let Some(pk) = embedded_public_key_b64() else {
        return Err("Update public key not configured in res/update-key.txt".to_owned());
    };
    verify_ecdsa_p256(pk, message, sig_b64)
}

fn cng_sha256_into(data: &[u8], out: &mut [u8; 32]) -> Result<(), String> {
    let mut alg: *mut c_void = std::ptr::null_mut();
    let mut hash_h: *mut c_void = std::ptr::null_mut();
    let alg_name = wide_z("SHA256");
    let st =
        unsafe { BCryptOpenAlgorithmProvider(&mut alg, alg_name.as_ptr(), std::ptr::null(), 0) };
    if st != 0 {
        return Err(format!("BCryptOpenAlgorithmProvider failed: 0x{st:08x}"));
    }
    let st = unsafe {
        BCryptCreateHash(
            alg,
            &mut hash_h,
            std::ptr::null_mut(),
            0,
            std::ptr::null(),
            0,
            0,
        )
    };
    if st != 0 {
        unsafe {
            let _ = BCryptCloseAlgorithmProvider(alg, 0);
        }
        return Err(format!("BCryptCreateHash failed: 0x{st:08x}"));
    }
    let st1 = unsafe { BCryptHashData(hash_h, data.as_ptr(), data.len() as u32, 0) };
    let st2 = if st1 == 0 {
        unsafe { BCryptFinishHash(hash_h, out.as_mut_ptr(), 32, 0) }
    } else {
        st1
    };
    unsafe {
        let _ = BCryptDestroyHash(hash_h);
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
    }
    if st2 != 0 {
        return Err(format!("SHA-256 CNG operation failed: 0x{st2:08x}"));
    }
    Ok(())
}

fn to_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0F) as usize] as char);
    }
    s
}

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(
        ph_algorithm: *mut *mut c_void,
        psz_alg_id: *const u16,
        psz_implementation: *const u16,
        dw_flags: u32,
    ) -> i32;
    fn BCryptCloseAlgorithmProvider(h_algorithm: *mut c_void, dw_flags: u32) -> i32;
    fn BCryptCreateHash(
        h_algorithm: *mut c_void,
        ph_hash: *mut *mut c_void,
        pb_hash_object: *mut u8,
        cb_hash_object: u32,
        pb_secret: *const u8,
        cb_secret: u32,
        dw_flags: u32,
    ) -> i32;
    fn BCryptHashData(
        h_hash: *mut c_void,
        pb_input: *const u8,
        cb_input: u32,
        dw_flags: u32,
    ) -> i32;
    fn BCryptFinishHash(
        h_hash: *mut c_void,
        pb_output: *mut u8,
        cb_output: u32,
        dw_flags: u32,
    ) -> i32;
    fn BCryptDestroyHash(h_hash: *mut c_void) -> i32;
    fn BCryptImportKeyPair(
        h_algorithm: *mut c_void,
        h_import_key: *mut c_void,
        psz_blob_type: *const u16,
        ph_key: *mut *mut c_void,
        pb_input: *const u8,
        cb_input: u32,
        dw_flags: u32,
    ) -> i32;
    fn BCryptVerifySignature(
        h_key: *mut c_void,
        p_padding_info: *const c_void,
        pb_hash: *const u8,
        cb_hash: u32,
        pb_signature: *const u8,
        cb_signature: u32,
        dw_flags: u32,
    ) -> i32;
    fn BCryptDestroyKey(h_key: *mut c_void) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_abc_vector() {
        let digest = sha256_bytes(b"abc").unwrap();
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn manifest_signed_text_normalizes_tag_and_hash() {
        let s = manifest_signed_text(
            "v3.1.0",
            12345,
            "AABBCC",
            "https://github.com/harshverma-25/Win-Mac-Bar/releases/download/v3.1.0/WinBar.exe",
        );
        assert_eq!(
            s,
            "winbar-v3\n3.1.0\n12345\naabbcc\nhttps://github.com/harshverma-25/Win-Mac-Bar/releases/download/v3.1.0/WinBar.exe"
        );
    }

    #[test]
    fn verify_rejects_malformed_lengths() {
        assert!(verify_ecdsa_p256("AAAA", b"hi", "AAAA").is_err());
    }

    #[test]
    fn embedded_public_key_decodes_to_64_bytes() {
        let key = embedded_public_key_b64().expect("public key present");
        let raw = crate::media::ytdlp_worker::decode_base64(key).expect("valid base64");
        assert!(raw.len() == 64 || raw.len() == 65);
    }
}
