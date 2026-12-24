//! 系统凭据库。目前只有 Windows 实现；其他系统的密钥仍存在数据目录里。

/// 按名字保存密钥。空字符串等于删除。
pub trait Vault: Send {
    fn get(&self, name: &str) -> Result<Option<String>, String>;
    fn set(&self, name: &str, secret: &str) -> Result<(), String>;
}

pub const SUPPORTED: bool = cfg!(windows);

#[cfg(not(windows))]
pub fn system() -> Option<Box<dyn Vault>> {
    None
}

#[cfg(windows)]
pub fn system() -> Option<Box<dyn Vault>> {
    Some(Box::new(windows::CredentialManager { prefix: "NaNaBigV" }))
}

#[cfg(windows)]
mod windows {
    use super::Vault;
    use std::io;
    use std::ptr;
    use windows_sys::Win32::Foundation::ERROR_NOT_FOUND;
    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree,
        CredReadW, CredWriteW,
    };

    /// Windows 凭据管理器，条目名为 `前缀/名字`。
    pub struct CredentialManager {
        pub prefix: &'static str,
    }

    impl CredentialManager {
        fn target(&self, name: &str) -> Vec<u16> {
            wide(&format!("{}/{name}", self.prefix))
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// 没有这一条不算错误。
    fn missing_or(error: io::Error) -> Result<(), String> {
        if error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
            Ok(())
        } else {
            Err(error.to_string())
        }
    }

    impl Vault for CredentialManager {
        fn get(&self, name: &str) -> Result<Option<String>, String> {
            let target = self.target(name);
            let mut found: *mut CREDENTIALW = ptr::null_mut();
            // SAFETY: 名称以 0 结尾；成功后 `found` 指向系统分配的内存，读完立即释放。
            unsafe {
                if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) == 0 {
                    return missing_or(io::Error::last_os_error()).map(|()| None);
                }
                let size = (*found).CredentialBlobSize as usize;
                let bytes = if size == 0 {
                    vec![]
                } else {
                    std::slice::from_raw_parts((*found).CredentialBlob, size).to_vec()
                };
                CredFree(found.cast());
                String::from_utf8(bytes)
                    .map(Some)
                    .map_err(|_| "保存的内容无法识别".into())
            }
        }

        fn set(&self, name: &str, secret: &str) -> Result<(), String> {
            let mut target = self.target(name);
            if secret.is_empty() {
                // SAFETY: 名称以 0 结尾。
                let deleted = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
                return if deleted == 0 {
                    missing_or(io::Error::last_os_error())
                } else {
                    Ok(())
                };
            }
            let mut blob = secret.as_bytes().to_vec();
            let mut user = wide("NaNaBigV");
            let credential = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: target.as_mut_ptr(),
                CredentialBlobSize: blob.len() as u32,
                CredentialBlob: blob.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                UserName: user.as_mut_ptr(),
                ..Default::default()
            };
            // SAFETY: 指针指向的缓冲区在调用期间有效，系统会复制内容。
            if unsafe { CredWriteW(&credential, 0) } == 0 {
                return Err(io::Error::last_os_error().to_string());
            }
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_secret_survives_the_round_trip_and_can_be_removed() {
            let vault = CredentialManager {
                prefix: "NaNaBigV-test",
            };
            let name = format!("round-trip-{}", std::process::id());
            assert_eq!(vault.get(&name), Ok(None));
            vault.set(&name, "密钥-1").unwrap();
            vault.set(&name, "密钥-2").unwrap();
            assert_eq!(vault.get(&name), Ok(Some("密钥-2".into())));
            vault.set(&name, "").unwrap();
            vault.set(&name, "").unwrap();
            assert_eq!(vault.get(&name), Ok(None));
        }
    }
}
