use aes_gcm::{
    aead::{rand_core::RngCore, AeadInPlace, OsRng},
    Aes256Gcm, KeyInit, Nonce,
};
use anyhow::{ensure, Result};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
};

pub const BLOCK: usize = 128 * 1024;
const EXTRA: usize = 12 + 16;

pub fn key() -> [u8; 32] {
    let mut key = [0; 32];
    OsRng.fill_bytes(&mut key);
    key
}

pub async fn write_block(
    file: &mut File,
    key: &[u8; 32],
    name: &str,
    size: u64,
    index: u64,
    data: &mut Vec<u8>,
) -> Result<()> {
    let mut nonce = [0; 12];
    OsRng.fill_bytes(&mut nonce);
    let aad = format!("{name}:{size}:{index}");
    Aes256Gcm::new(key.into())
        .encrypt_in_place(Nonce::from_slice(&nonce), aad.as_bytes(), data)
        .map_err(|_| anyhow::anyhow!("Telegram media encryption failed"))?;
    file.write_all(&nonce).await?;
    file.write_all(data).await?;
    data.clear();
    Ok(())
}

pub fn plain_size(len: u64) -> Option<u64> {
    let records = len.div_ceil((BLOCK + EXTRA) as u64);
    let size = len.checked_sub(records * EXTRA as u64)?;
    (size > 0 && size.div_ceil(BLOCK as u64) == records).then_some(size)
}

pub async fn read_range(
    file: &mut File,
    key: &[u8; 32],
    name: &str,
    size: u64,
    start: u64,
    length: u64,
) -> Result<Vec<u8>> {
    ensure!(start < size && length <= size - start && length <= 1024 * 1024);
    let first = start / BLOCK as u64;
    file.seek(std::io::SeekFrom::Start(first * (BLOCK + EXTRA) as u64))
        .await?;
    let mut result = Vec::with_capacity(length as usize);
    let mut data = Vec::with_capacity(BLOCK + 16);
    for index in first..(start + length).div_ceil(BLOCK as u64) {
        let offset = index * BLOCK as u64;
        let mut nonce = [0; 12];
        file.read_exact(&mut nonce).await?;
        data.resize((size - offset).min(BLOCK as u64) as usize + 16, 0);
        file.read_exact(&mut data).await?;
        let aad = format!("{name}:{size}:{index}");
        Aes256Gcm::new(key.into())
            .decrypt_in_place(Nonce::from_slice(&nonce), aad.as_bytes(), &mut data)
            .map_err(|_| anyhow::anyhow!("Telegram media authentication failed"))?;
        let from = start.saturating_sub(offset) as usize;
        let end = data.len().min((start + length - offset) as usize);
        result.extend_from_slice(&data[from..end]);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encrypted_seek() {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(async {
                let key = key();
                let mut file = File::from_std(tempfile::tempfile().unwrap());
                let size = BLOCK as u64 + 3;
                write_block(&mut file, &key, "clip", size, 0, &mut vec![7; BLOCK])
                    .await
                    .unwrap();
                write_block(&mut file, &key, "clip", size, 1, &mut vec![8; 3])
                    .await
                    .unwrap();
                file.flush().await.unwrap();
                assert_eq!(plain_size(file.metadata().await.unwrap().len()), Some(size));
                assert_eq!(
                    read_range(&mut file, &key, "clip", size, size - 5, 5)
                        .await
                        .unwrap(),
                    [7, 7, 8, 8, 8]
                );
                assert!(read_range(&mut file, &key, "clip", size - 1, 0, 1)
                    .await
                    .is_err());
                assert!(read_range(&mut file, &[0; 32], "clip", size, 0, 1)
                    .await
                    .is_err());
                file.seek(std::io::SeekFrom::Start(25)).await.unwrap();
                file.write_all(&[0; 16]).await.unwrap();
                assert!(read_range(&mut file, &key, "clip", size, 0, 1)
                    .await
                    .is_err());
            });
    }
}
