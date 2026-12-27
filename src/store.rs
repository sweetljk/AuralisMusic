//! Per-user data and atomic saves. Login sessions use Windows DPAPI or the
//! Linux desktop's Secret Service. No login tokens go into library.json.
use crate::model::*;
use anyhow::{bail, Context, Result};
use serde::{de::DeserializeOwned, Serialize};
#[cfg(windows)]
use std::ptr::{null, null_mut};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
    Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH},
};
#[derive(Clone)]
pub struct Store {
    pub root: PathBuf,
}

impl Store {
    pub fn open(profile: Option<PathBuf>) -> Result<Self> {
        let root = match profile {
            Some(path) => std::path::absolute(path)?,
            #[cfg(target_os = "linux")]
            None => linux::data_dir()?,
            #[cfg(windows)]
            None => PathBuf::from(std::env::var_os("LOCALAPPDATA").context("找不到用户数据目录")?)
                .join(crate::APP_NAME),
        };
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new()
                .mode(0o700)
                .recursive(true)
                .create(root.join("covers"))?;
        }
        #[cfg(windows)]
        fs::create_dir_all(root.join("covers"))?;
        Ok(Self { root })
    }
    pub fn load<T: Default + DeserializeOwned>(&self, name: &str) -> T {
        fs::read(self.root.join(name))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        replace(&self.root.join(name), &serde_json::to_vec(value)?)
    }
    pub fn device(&self) -> Device {
        if let Ok(d) = fs::read(self.root.join("device.json")) {
            if let Ok(v) = serde_json::from_slice::<Device>(&d) {
                if v.guid.len() == 32 && v.guid.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return v;
                }
            }
        }
        let d = Device::default();
        let _ = self.save("device.json", &d);
        d
    }
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
impl Store {
    pub(crate) fn secret(&self, s: Source) -> PathBuf {
        self.root.join(format!("{}.dpapi", s.key()))
    }
    pub fn sign_out(&self, s: Source) -> Result<()> {
        let file = self.secret(s);
        if file.exists() {
            fs::remove_file(file)?
        }
        Ok(())
    }
    pub fn remember(&self, a: &Account) -> Result<()> {
        if !a.signed_in() {
            bail!("登录凭据不完整")
        }
        let mut plain = serde_json::to_vec(a)?;
        let cipher = protect(&mut plain, true);
        plain.fill(0);
        replace(&self.secret(a.src), &cipher?)
    }
    pub fn session(&self, s: Source) -> Option<Account> {
        let mut bytes = fs::read(self.secret(s)).ok()?;
        if bytes.len() > 1024 * 1024 {
            return None;
        }
        let mut plain = protect(&mut bytes, false).ok()?;
        let account = serde_json::from_slice::<Account>(&plain).ok();
        plain.fill(0);
        account.filter(|a| a.src == s && a.signed_in())
    }
}
#[cfg(windows)]
fn protect(bytes: &mut [u8], write: bool) -> Result<Vec<u8>> {
    let src = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_mut_ptr(),
    };
    let mut dest = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // The buffer is owned by Crypt32 until released with LocalFree.
    unsafe {
        let ok = if write {
            CryptProtectData(
                &src,
                null(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dest,
            )
        } else {
            CryptUnprotectData(
                &src,
                null_mut(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dest,
            )
        };
        if ok == 0 || dest.pbData.is_null() {
            bail!("Windows 无法存取本地登录信息")
        }
        let data = std::slice::from_raw_parts_mut(dest.pbData, dest.cbData as usize);
        let copy = data.to_vec();
        data.fill(0);
        LocalFree(dest.pbData.cast());
        Ok(copy)
    }
}
pub fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!("{:016x}.tmp", rand::random::<u64>()));
    let mut opts = fs::OpenOptions::new();
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.write(true).create_new(true).open(&tmp)?;
    let result = (|| -> Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        commit_file(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
#[cfg(windows)]
fn commit_file(tmp: &Path, path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    if unsafe {
        MoveFileExW(
            wide(tmp).as_ptr(),
            wide(path).as_ptr(),
            MOVEFILE_WRITE_THROUGH | MOVEFILE_REPLACE_EXISTING,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
#[cfg(target_os = "linux")]
fn commit_file(tmp: &Path, path: &Path) -> Result<()> {
    fs::rename(tmp, path)?;
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn windows_session_roundtrip() {
        let mut x = b"local_test_session_do_not_log".to_vec();
        let mut y = protect(&mut x, true).unwrap();
        assert_ne!(x, y);
        assert_eq!(x, protect(&mut y, false).unwrap());
    }
}
