//! One secret per name in Windows Credential Manager, readable only by the signed-in person.
//! Calls run on the lookup thread.

#[derive(Clone, PartialEq)]
pub struct Credential {
    pub user: String,
    pub secret: String,
}
/// Longest secret Windows stores, in bytes.
const SECRET_LIMIT: usize = 2560;

#[cfg(windows)]
mod native {
    use super::*;
    use std::{ptr, slice};
    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree,
        CredReadW, CredWriteW,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    pub fn read(name: &str) -> Option<Credential> {
        let target = wide(name);
        let mut found: *mut CREDENTIALW = ptr::null_mut();
        // SAFETY: `target` is null-terminated and outlives the call. On success `found` is one
        // valid allocation: its user name is null or a null-terminated string and its blob has the
        // stated size. Both are copied before the single CredFree.
        unsafe {
            if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) == 0 || found.is_null()
            {
                return None;
            }
            let entry = &*found;
            let user = if entry.UserName.is_null() {
                String::new()
            } else {
                let length = (0..).take_while(|&i| *entry.UserName.add(i) != 0).count();
                String::from_utf16_lossy(slice::from_raw_parts(entry.UserName, length))
            };
            let secret = if entry.CredentialBlob.is_null() {
                None
            } else {
                let size = entry.CredentialBlobSize as usize;
                String::from_utf8(slice::from_raw_parts(entry.CredentialBlob, size).to_vec()).ok()
            };
            CredFree(found.cast());
            Some(Credential {
                user,
                secret: secret?,
            })
        }
    }

    pub fn write(name: &str, credential: &Credential) -> bool {
        if credential.secret.len() > SECRET_LIMIT || credential.user.contains('\0') {
            return false;
        }
        let (mut target, mut user) = (wide(name), wide(&credential.user));
        let mut secret = credential.secret.clone().into_bytes();
        let entry = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            CredentialBlobSize: secret.len() as u32,
            CredentialBlob: secret.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: user.as_mut_ptr(),
            ..CREDENTIALW::default()
        };
        // SAFETY: Strings are null-terminated, the blob has the stated size, unused pointers are
        // null, and all buffers outlive this call, which copies them.
        unsafe { CredWriteW(&entry, 0) != 0 }
    }

    pub fn remove(name: &str) -> bool {
        let target = wide(name);
        // SAFETY: `target` is null-terminated and outlives the call.
        unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) != 0 }
    }
}
#[cfg(not(windows))]
mod native {
    use super::Credential;
    pub fn read(_name: &str) -> Option<Credential> {
        None
    }
    pub fn write(_name: &str, credential: &Credential) -> bool {
        let _ = credential.secret.len() > super::SECRET_LIMIT;
        false
    }
    pub fn remove(_name: &str) -> bool {
        false
    }
}
pub use native::{read, remove, write};

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_stored_replaced_and_removed() {
        let name = format!("Hushframe test {}", std::process::id());
        assert!(read(&name).is_none());
        for secret in ["key\npass é", "second"] {
            let wanted = Credential {
                user: "nobody".into(),
                secret: secret.into(),
            };
            assert!(write(&name, &wanted));
            assert!(read(&name) == Some(wanted));
        }
        let long = Credential {
            user: String::new(),
            secret: "x".repeat(SECRET_LIMIT + 1),
        };
        assert!(!write(&name, &long));
        assert!(remove(&name) && read(&name).is_none() && !remove(&name));
    }
}
