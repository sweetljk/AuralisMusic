use super::*;
use keyring::Entry;
use sha2::{Digest, Sha256};
use std::env;

#[cfg(target_os = "linux")]
const SESSION_MARKER: &[u8] = b"secret-service-v1\n";
#[cfg(target_os = "macos")]
const SESSION_MARKER: &[u8] = b"apple-keychain-v1\n";

#[cfg(target_os = "macos")]
pub(super) fn data_dir() -> Result<PathBuf> {
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .context("找不到用户主目录，请指定 --profile")?;
    Ok(home
        .join("Library/Application Support")
        .join(crate::APP_NAME))
}

#[cfg(target_os = "linux")]
pub(super) fn data_dir() -> Result<PathBuf> {
    let base = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/share"))
        })
        .context("找不到用户数据目录，请指定 --profile")?;
    Ok(base.join(crate::APP_NAME))
}

impl Store {
    // An opaque marker avoids waking or unlocking a keyring when logged out.
    // Include the profile path so another --profile cannot pick up a login.
    pub(crate) fn secret(&self, src: Source) -> PathBuf {
        self.root.join(format!("{}.session", src.key()))
    }

    fn entry(&self, src: Source) -> Result<Entry> {
        let dir = self.root.canonicalize()?;
        let id = hex::encode(Sha256::digest(dir.as_os_str().as_encoded_bytes()));
        Ok(Entry::new(
            "io.github.sweetljk.AuralisMusic",
            &format!("{}-{id}", src.key()),
        )?)
    }

    pub fn sign_out(&self, src: Source) -> Result<()> {
        let marker = self.secret(src);
        if !marker.try_exists()? {
            return Ok(());
        }
        match self.entry(src)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(e.into()),
        }
        fs::remove_file(marker)?;
        Ok(())
    }

    pub fn remember(&self, account: &Account) -> Result<()> {
        if !account.signed_in() {
            bail!("登录凭据不完整")
        }
        let marker = self.secret(account.src);
        let entry = self.entry(account.src)?;
        let mut data = serde_json::to_vec(account)?;
        let result = entry.set_secret(&data);
        data.fill(0);
        if let Err(error) = result {
            // Never restore a stale account if an account switch failed to persist.
            let _ = fs::remove_file(&marker);
            return Err(error.into());
        }
        if let Err(error) = replace(&marker, SESSION_MARKER) {
            let _ = entry.delete_credential();
            return Err(error);
        }
        Ok(())
    }

    pub fn session(&self, src: Source) -> Option<Account> {
        if !self.secret(src).is_file() {
            return None;
        }
        let mut data = self.entry(src).ok()?.get_secret().ok()?;
        let result = serde_json::from_slice::<Account>(&data).ok();
        data.fill(0);
        result.filter(|a| a.src == src && a.signed_in())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn private_profile_and_atomic_replacement() {
        let dir = env::temp_dir().join(format!("auralis-profile-{:016x}", rand::random::<u64>()));
        let store = Store::open(Some(dir.clone())).unwrap();
        store.save("settings.json", &1).unwrap();
        store.save("settings.json", &2).unwrap();
        assert_eq!(store.load::<u8>("settings.json"), 2);
        for path in [dir.clone(), dir.join("covers"), dir.join("settings.json")] {
            assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "Requires an isolated Secret Service"]
    fn linux_keyring_roundtrip() {
        keyring_roundtrip()
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "Requires an unlocked test login keychain"]
    fn macos_keyring_roundtrip() {
        keyring_roundtrip()
    }

    fn keyring_roundtrip() {
        let dir =
            env::temp_dir().join(format!("auralis-credential-{:016x}", rand::random::<u64>()));
        let store = Store::open(Some(dir.clone())).unwrap();
        let src = Source::Qq;
        let account = Account {
            src,
            id: "42".into(),
            token: "offline-test-only".into(),
            ..Default::default()
        };
        store.remember(&account).unwrap();
        assert_eq!(fs::read(store.secret(src)).unwrap(), SESSION_MARKER);
        assert_eq!(
            Store::open(Some(dir.clone()))
                .unwrap()
                .session(src)
                .unwrap()
                .token,
            account.token
        );
        store.sign_out(src).unwrap();
        assert!(matches!(
            store.entry(src).unwrap().get_secret(),
            Err(keyring::Error::NoEntry)
        ));
        fs::remove_dir_all(dir).unwrap();
    }
}
