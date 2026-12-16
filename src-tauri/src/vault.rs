use anyhow::{ensure, Result};
use rusqlite::{params, Connection};
use std::{fs, io::Read, path::Path};

fn keyed(path: &Path, key: &str) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.pragma_update(None, "key", key)?;
    let _: String = db.query_row("PRAGMA cipher_version", [], |r| r.get(0))?;
    db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))?;
    Ok(db)
}

pub fn open(dir: &Path) -> Result<Connection> {
    let path = dir.join("localchat.db");
    let keys = dir.join("database-key");
    let existing = path.try_exists()? && path.metadata()?.len() > 0;
    let mut header = [0; 16];
    if existing {
        fs::File::open(&path)?.read_exact(&mut header)?;
    }
    let plain = &header == b"SQLite format 3\0";
    if existing && !plain {
        ensure!(
            keys.join(".profile-key").try_exists()?,
            "Thiếu khóa localchat.db"
        );
    }
    let key = crate::local_key::load(&keys).map_err(anyhow::Error::msg)?;
    if plain {
        migrate(&path, &key)?;
    }
    let db = crate::db::initialize(keyed(&path, &key)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(db)
}

fn migrate(path: &Path, key: &str) -> Result<()> {
    let tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    let old = Connection::open(path)?;
    // Keep the source locked through verification and replacement.
    old.execute_batch(
        "PRAGMA journal_mode=DELETE; PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT;",
    )?;
    old.execute(
        "ATTACH DATABASE ?1 AS sealed KEY ?2",
        params![
            tmp.path()
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("Đường dẫn database không hợp lệ"))?,
            key
        ],
    )?;
    old.query_row("SELECT sqlcipher_export('sealed')", [], |_| Ok(()))?;
    old.execute_batch("DETACH DATABASE sealed")?;
    {
        let copy = keyed(tmp.path(), key)?;
        let check: String = copy.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        ensure!(check == "ok", "Bản sao dữ liệu bị lỗi");
        let mut tables = old.prepare(
            "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
        )?;
        for table in tables.query_map([], |row| row.get::<_, String>(0))? {
            let sql = format!("SELECT count(*) FROM \"{}\"", table?.replace('"', "\"\""));
            let count = |db: &Connection| db.query_row(&sql, [], |r| r.get::<_, i64>(0));
            ensure!(count(&old)? == count(&copy)?, "Thiếu dữ liệu sau mã hóa");
        }
    }
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_export_preserves_original() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("localchat.db");
        fs::write(&path, b"SQLite format 3\0invalid database")?;
        let original = fs::read(&path)?;
        assert!(open(dir.path()).is_err());
        assert_eq!(original, fs::read(path)?);
        Ok(())
    }

    #[test]
    fn migrate_and_reopen() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("localchat.db");
        let db = Connection::open(&path)?;
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE notes(id INTEGER PRIMARY KEY AUTOINCREMENT, source TEXT, content TEXT, pinned INTEGER, created_at TEXT);
            INSERT INTO notes VALUES(42,'manual','private-note',1,'today');")?;
        drop(db);
        for _ in 0..2 {
            let db = open(dir.path())?;
            let note: String = db.query_row(
                "SELECT content FROM notes WHERE id=42 AND pinned=1",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(note, "private-note");
        }
        assert!(keyed(&path, "wrong").is_err());
        let data = fs::read(&path)?;
        assert!(!data.windows(12).any(|w| w == b"private-note"));
        fs::remove_file(dir.path().join("database-key/.profile-key"))?;
        assert!(open(dir.path()).is_err());
        assert_eq!(data, fs::read(path)?);
        Ok(())
    }

    #[test]
    fn new_database_is_encrypted() -> Result<()> {
        let dir = tempfile::tempdir()?;
        drop(open(dir.path())?);
        let path = dir.path().join("localchat.db");
        assert!(!fs::read(path)?.starts_with(b"SQLite format 3"));
        drop(open(dir.path())?);
        Ok(())
    }
}
