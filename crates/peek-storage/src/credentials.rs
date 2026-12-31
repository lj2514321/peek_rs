//! Native Windows Credential Manager store for AccessTokens (zero plaintext tokens in SQLite).

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use windows_sys::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
    CRED_TYPE_GENERIC,
};

use crate::StorageError;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn token_target_name(server_id: &str, user_id: &str) -> String {
    format!("PEeK/token/{server_id}/{user_id}")
}

pub fn write_secret(target: &str, secret: &str) -> Result<(), StorageError> {
    let mut wide_target = to_wide(target);
    let mut wide_user = to_wide("PEeK");
    let bytes = secret.as_bytes();

    let cred = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: wide_target.as_mut_ptr(),
        Comment: ptr::null_mut(),
        LastWritten: unsafe { std::mem::zeroed() },
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_ptr() as *mut u8,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: ptr::null_mut(),
        TargetAlias: ptr::null_mut(),
        UserName: wide_user.as_mut_ptr(),
    };

    let ok = unsafe { CredWriteW(&cred, 0) };
    if ok == 0 {
        return Err(StorageError::Credential(format!(
            "CredWriteW failed for target {target}"
        )));
    }
    Ok(())
}

pub fn read_secret(target: &str) -> Result<Option<String>, StorageError> {
    let wide_target = to_wide(target);
    let mut pcred: *mut CREDENTIALW = ptr::null_mut();
    let ok = unsafe { CredReadW(wide_target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut pcred) };
    if ok == 0 || pcred.is_null() {
        return Ok(None);
    }
    let result = unsafe {
        let cred = &*pcred;
        let slice = std::slice::from_raw_parts(
            cred.CredentialBlob,
            cred.CredentialBlobSize as usize,
        );
        let s = std::str::from_utf8(slice).ok().map(str::to_string);
        CredFree(pcred as *const _);
        s
    };
    Ok(result)
}

pub fn delete_secret(target: &str) -> Result<(), StorageError> {
    let wide_target = to_wide(target);
    let _ = unsafe { CredDeleteW(wide_target.as_ptr(), CRED_TYPE_GENERIC, 0) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_windows_credential_manager() {
        let target = "PEeK/test/phase1_roundtrip";
        let _ = delete_secret(target);
        write_secret(target, "ephemeral_token_value").unwrap();
        assert_eq!(
            read_secret(target).unwrap().as_deref(),
            Some("ephemeral_token_value")
        );
        delete_secret(target).unwrap();
        assert_eq!(read_secret(target).unwrap(), None);
    }
}
