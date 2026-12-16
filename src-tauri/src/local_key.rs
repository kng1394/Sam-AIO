use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};

pub fn load(dir: &Path) -> Result<String, String> {
    read_or_create(dir).map_err(|e| format!("Không mở được khóa cục bộ: {e}"))
}

fn read_or_create(dir: &Path) -> io::Result<String> {
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    let path = dir.join(".profile-key");
    if !path.try_exists()? {
        if fs::read_dir(dir)?.next().is_some() {
            return Err(io::Error::other("Thiếu khóa của hồ sơ hiện có"));
        }
        let mut bytes = [0u8; 32];
        fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
        for byte in &mut bytes {
            *byte = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
                [(*byte & 63) as usize];
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }
    if !fs::symlink_metadata(&path)?.is_file() {
        return Err(io::Error::other("Tệp khóa không hợp lệ"));
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let key = fs::read_to_string(path)?;
    if key.len() != 32
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
    {
        return Err(io::Error::other("Khóa bị hỏng, không ghi đè"));
    }
    Ok(key)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_are_private_stable_and_not_replaced() {
        let dir = std::env::temp_dir().join(format!("sam-key-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let a = load(&dir).unwrap();
        assert!(a == load(&dir).unwrap());
        let path = dir.join(".profile-key");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        fs::write(&path, b"broken").unwrap();
        assert!(load(&dir).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"broken");
        fs::remove_dir_all(&dir).unwrap();
    }
}
