use crate::vault;
use aes_gcm::{
    aead::{Aead, Payload},
    Aes256Gcm, KeyInit, Nonce,
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const MAGIC: &[u8] = b"SAMTH01";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

pub(crate) struct Cache {
    dir: PathBuf,
    cipher: Aes256Gcm,
}

impl Cache {
    pub fn new(dir: PathBuf, account: &str, master: &[u8; 32]) -> Self {
        let key = vault::derive_subkey(master, format!("zalo-thumb-v1:{account}").as_bytes());
        Self {
            dir,
            cipher: Aes256Gcm::new((&key).into()),
        }
    }

    fn open(&self, name: &str, data: &[u8]) -> Option<Vec<u8>> {
        let body = data.strip_prefix(MAGIC)?;
        if body.len() < 12 + 16 {
            return None;
        }
        let (nonce, msg) = body.split_at(12);
        self.cipher
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg,
                    aad: name.as_bytes(),
                },
            )
            .ok()
    }

    fn encrypted_path(&self, name: &str) -> PathBuf {
        self.dir.join(name).with_extension("enc")
    }

    pub fn save(&self, name: &str, png: &[u8], migrating: bool) -> Result<(), String> {
        let nonce = vault::random_bytes::<12>()?;
        let sealed = self
            .cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: png,
                    aad: name.as_bytes(),
                },
            )
            .map_err(|_| "Không mã hóa được ảnh")?;
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir).map_err(|e| e.to_string())?;
        for part in [MAGIC, &nonce, &sealed] {
            tmp.write_all(part).map_err(|e| e.to_string())?;
        }
        if migrating {
            let saved = fs::read(tmp.path()).map_err(|e| e.to_string())?;
            if self.open(name, &saved).as_deref() != Some(png) {
                return Err("Không xác minh được ảnh".into());
            }
        }
        tmp.persist(self.encrypted_path(name))
            .map_err(|e| e.to_string())?;
        if migrating {
            fs::remove_file(self.dir.join(name)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let path = self.encrypted_path(name);
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            if let Ok(bytes) = fs::read(path) {
                if let Some(png) = self.open(name, &bytes) {
                    return Some(png);
                }
            }
        }
        self.convert_legacy(name)
    }

    fn convert_legacy(&self, name: &str) -> Option<Vec<u8>> {
        let path = self.dir.join(name);
        if !fs::symlink_metadata(&path).ok()?.is_file() {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        if bytes.starts_with(PNG) {
            if self.save(name, &bytes, true).is_err() {
                eprintln!("Zalo: chưa mã hóa được ảnh đệm cũ");
            }
            return Some(bytes);
        }
        None
    }

    fn migrate(&self) {
        if !fs::symlink_metadata(&self.dir).is_ok_and(|m| m.is_dir()) {
            return;
        }
        let Ok(files) = fs::read_dir(&self.dir) else {
            return;
        };
        for entry in files.flatten() {
            let file = entry.file_name();
            let Some(name) = file.to_str() else { continue };
            let Some((hash, width)) = name.strip_suffix(".png").and_then(|s| s.split_once('-'))
            else {
                continue;
            };
            if !matches!(hash.len(), 16 | 24)
                || !hash.bytes().all(|b| b.is_ascii_hexdigit())
                || width.parse::<u32>().is_err()
                || !entry.file_type().is_ok_and(|t| t.is_file())
            {
                continue;
            }
            self.convert_legacy(name);
        }
    }
}

pub fn migrate_all(base: &Path, master: &[u8; 32]) {
    Cache::new(base.join("thumbs"), "", master).migrate();
    let Ok(accounts) = fs::read_dir(base.join("accounts")) else {
        return;
    };
    for account in accounts.flatten() {
        if account.file_type().is_ok_and(|t| t.is_dir()) {
            if let Some(uid) = account.file_name().to_str() {
                Cache::new(account.path().join("thumbs"), uid, master).migrate();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrate_and_authenticate() {
        let dir = tempfile::tempdir().unwrap();
        let name = "0123456789abcdef01234567-540.png";
        let folder = dir.path().join("accounts/42/thumbs");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(name);
        let png = [PNG, b"private photo"].concat();
        fs::write(&path, &png).unwrap();
        fs::write(folder.join("other.png"), &png).unwrap();
        migrate_all(dir.path(), &[7; 32]);
        assert!(!path.exists());
        let path = path.with_extension("enc");
        let sealed = fs::read(&path).unwrap();
        migrate_all(dir.path(), &[7; 32]);
        assert_eq!(fs::read(&path).unwrap(), sealed);
        assert!(sealed.starts_with(MAGIC));
        assert_eq!(fs::read(folder.join("other.png")).unwrap(), png);
        let cache = Cache::new(folder.clone(), "42", &[7; 32]);
        assert_eq!(cache.read(name).unwrap(), png);
        assert!(Cache::new(folder.clone(), "43", &[7; 32])
            .read(name)
            .is_none());
        assert!(Cache::new(folder, "42", &[8; 32]).read(name).is_none());
        assert!(cache.open("swapped", &sealed).is_none());
        cache.save(name, &png, false).unwrap();
        let mut changed = fs::read(&path).unwrap();
        assert_ne!(changed, sealed);
        *changed.last_mut().unwrap() ^= 1;
        fs::write(&path, &changed).unwrap();
        assert!(cache.read(name).is_none());
        assert!(cache.open(name, &sealed[..10]).is_none());
    }
}
