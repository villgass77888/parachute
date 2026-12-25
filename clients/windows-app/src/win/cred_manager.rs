//! Provider keys in Windows Credential Manager, as generic credentials named
//! `ai.parachute.app/<KEY NAME>`. They stay on this computer
//! (`CRED_PERSIST_LOCAL_MACHINE` never roams). Any program running as the
//! user can read them, as with an environment variable.

use std::ptr;

use freefall_windows::secret::wipe;
use windows::Win32::Foundation::{ERROR_NOT_FOUND, FILETIME};
use windows::Win32::Security::Credentials::{
    CRED_FLAGS, CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW,
    CredEnumerateW, CredFree, CredReadW, CredWriteW,
};
use windows::core::{Error, HSTRING, PWSTR};

use crate::secrets::{Secret, SecretStore};

pub const PREFIX: &str = "ai.parachute.app/";

pub struct CredManager {
    prefix: String,
}

impl Default for CredManager {
    fn default() -> Self {
        Self::with_prefix(PREFIX)
    }
}

/// "Not set" is no error.
fn found<T>(result: windows::core::Result<T>) -> Result<Option<T>, String> {
    match result {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.code() == Error::from(ERROR_NOT_FOUND).code() => Ok(None),
        Err(e) => Err(format!("Credential Manager: {e}")),
    }
}

/// One credential's key, read out of memory Windows allocated, which is
/// overwritten.
///
/// # Safety
/// `c` is a credential Windows returned that is not freed yet.
unsafe fn take(c: *mut CREDENTIALW) -> Option<Secret> {
    // SAFETY: by contract; the blob has the size given.
    unsafe {
        let c = &mut *c;
        if c.CredentialBlob.is_null() || c.CredentialBlobSize == 0 {
            return None;
        }
        let blob = std::slice::from_raw_parts_mut(c.CredentialBlob, c.CredentialBlobSize as usize);
        let text = std::str::from_utf8(blob).map(str::to_string);
        wipe(blob);
        Secret::new(text.ok()?).ok()
    }
}

impl CredManager {
    /// Tests keep theirs apart from the app's.
    pub fn with_prefix(prefix: &str) -> Self {
        CredManager { prefix: prefix.into() }
    }

    fn target(&self, name: &str) -> HSTRING {
        HSTRING::from(format!("{}{name}", self.prefix))
    }
}

impl SecretStore for CredManager {
    fn save(&self, name: &str, key: &Secret) -> Result<(), String> {
        let blob = key.expose().as_bytes();
        if blob.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err("the key is too long to be one".into());
        }
        let target = self.target(name);
        let user = HSTRING::from(name);
        let credential = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_ptr().cast_mut()),
            LastWritten: FILETIME::default(),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: PWSTR(user.as_ptr().cast_mut()),
            ..Default::default()
        };
        // SAFETY: Windows only reads the structure; the strings and the key outlive the call.
        unsafe { CredWriteW(&credential, 0) }.map_err(|e| format!("Credential Manager: {e}"))
    }

    fn read(&self, name: &str) -> Result<Option<Secret>, String> {
        let mut c: *mut CREDENTIALW = ptr::null_mut();
        // SAFETY: a valid out pointer; what comes back is freed once, after its last use.
        unsafe {
            if found(CredReadW(&self.target(name), CRED_TYPE_GENERIC, None, &mut c))?.is_none() {
                return Ok(None);
            }
            let key = take(c);
            CredFree(c.cast());
            Ok(key)
        }
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        // SAFETY: a string that outlives the call.
        found(unsafe { CredDeleteW(&self.target(name), CRED_TYPE_GENERIC, None) }).map(|_| ())
    }

    fn names(&self) -> Result<Vec<String>, String> {
        let (mut count, mut list) = (0, ptr::null_mut());
        let filter = HSTRING::from(format!("{}*", self.prefix));
        let mut names = Vec::new();
        // SAFETY: valid out pointers; `count` credentials are read, then all are freed once.
        unsafe {
            if found(CredEnumerateW(&filter, None, &mut count, &mut list))?.is_none() {
                return Ok(names);
            }
            for i in 0..count as usize {
                let c = *list.add(i);
                // Only the names are wanted; the keys that came along are overwritten.
                drop(take(c));
                if (*c).Type == CRED_TYPE_GENERIC
                    && let Ok(target) = (*c).TargetName.to_string()
                    && let Some(name) = target.strip_prefix(&self.prefix)
                {
                    names.push(name.to_string());
                }
            }
            CredFree(list.cast());
        }
        names.sort();
        Ok(names)
    }
}
