//! A copy of the database every day, beside it, and the way back.
//!
//! The opt-out list is the owners' word, and GitHub can't tell us it again. These copies are on
//! the same disk as the database, so somewhere else needs a copy too.

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{ensure, Context, Result};
use chrono::Utc;
use rusqlite::{Connection, OpenFlags};

const KEEP: usize = 14;
const PREFIX: &str = "registry-";

fn folder(db_path: &Path) -> PathBuf {
    db_path.with_file_name("backups")
}

/// Checked every hour, so that a restart or a failed attempt delays a day's copy only a little.
pub async fn every_day(db_path: PathBuf) {
    let mut hourly = tokio::time::interval(Duration::from_secs(60 * 60));
    loop {
        hourly.tick().await;
        let path = db_path.clone();
        let day = Utc::now().format("%Y-%m-%d").to_string();
        match tokio::task::spawn_blocking(move || back_up(&path, &day)).await {
            Ok(Ok(Some(made))) => tracing::info!(path = %made.display(), "database copied"),
            Ok(Ok(None)) => {}
            Ok(Err(error)) => tracing::error!("could not copy the database: {error:#}"),
            Err(error) => tracing::error!(%error, "copying the database ended early"),
        }
    }
}

/// The new copy, or nothing when the day already has one.
fn back_up(db_path: &Path, day: &str) -> Result<Option<PathBuf>> {
    let folder = folder(db_path);
    let done = folder.join(format!("{PREFIX}{day}.db"));
    if done.exists() {
        return Ok(None);
    }
    fs::create_dir_all(&folder).with_context(|| format!("could not make {}", folder.display()))?;
    let unfinished = folder.join("unfinished.db");
    if unfinished.exists() {
        fs::remove_file(&unfinished)?;
    }
    // SQLite writes into an empty file, so the copy is as private as the database from the start.
    drop(patchhive_product_core::sqlite::open_private(&unfinished)?);
    let source = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    source.busy_timeout(Duration::from_secs(10))?;
    source.execute(
        "VACUUM INTO ?1",
        [unfinished.to_str().context("the path is not text")?],
    )?;
    check(&unfinished)?;
    fs::rename(&unfinished, &done)?;
    let copies = copies(&folder)?;
    for old in &copies[..copies.len().saturating_sub(KEEP)] {
        fs::remove_file(old)?;
    }
    Ok(Some(done))
}

/// The daily copies, oldest first.
fn copies(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        if name
            .to_str()
            .is_some_and(|name| name.starts_with(PREFIX) && name.ends_with(".db"))
        {
            found.push(entry.path());
        }
    }
    found.sort();
    Ok(found)
}

fn check(path: &Path) -> Result<()> {
    let copy = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let answer: String = copy.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    ensure!(answer == "ok", "{} is damaged: {answer}", path.display());
    copy.query_row("SELECT COUNT(*) FROM repository_opt_outs", [], |_| Ok(()))
        .with_context(|| format!("{} is not a copy of the registry", path.display()))?;
    Ok(())
}

/// `patchhive-registry restore <day>`, while the registry is stopped. The database it replaces
/// stays beside the new one.
pub fn restore(db_path: &Path, day: Option<&str>) -> Result<String> {
    let folder = folder(db_path);
    let copy = match day {
        Some(day) => {
            ensure!(
                day.len() == 10 && day.bytes().all(|b| b.is_ascii_digit() || b == b'-'),
                "The day must look like 2026-12-31"
            );
            folder.join(format!("{PREFIX}{day}.db"))
        }
        None => copies(&folder)
            .ok()
            .and_then(|mut all| all.pop())
            .with_context(|| format!("There are no copies in {}", folder.display()))?,
    };
    ensure!(copy.exists(), "There is no copy at {}", copy.display());
    check(&copy)?;
    let beside = |suffix: &str| {
        let mut name = OsString::from(db_path);
        name.push(suffix);
        PathBuf::from(name)
    };
    let ready = beside(".restoring");
    fs::copy(&copy, &ready)?;
    let replaced = format!(".replaced-{}", Utc::now().format("%Y%m%dT%H%M%S"));
    // The `-wal` file belongs to the old database. Left here, SQLite would apply it to the new one.
    for part in ["", "-wal", "-shm"] {
        if beside(part).exists() {
            fs::rename(beside(part), beside(&format!("{replaced}{part}")))?;
        }
    }
    fs::rename(&ready, db_path)?;
    Ok(format!(
        "Restored {}. The database before it is {}.",
        copy.display(),
        beside(&replaced).display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::RegistryStore;

    #[test]
    fn a_copy_brings_the_list_back() {
        let folder = std::env::temp_dir().join(format!("registry-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&folder).unwrap();
        let db = folder.join("registry.db");
        assert!(restore(&db, None).is_err());

        let names = |db: &Path| -> Vec<String> {
            let store = RegistryStore::new(db.to_path_buf());
            let list = store.repository_opt_outs().unwrap();
            list.into_iter().map(|entry| entry.repository).collect()
        };
        let store = RegistryStore::new(db.clone());
        store.init().unwrap();
        store
            .assert_repository_opt_out("a/kept", 1, "a", "")
            .unwrap();
        for day in 10..26 {
            let made = back_up(&db, &format!("2026-12-{day}")).unwrap();
            assert!(made.is_some());
        }
        assert!(back_up(&db, "2026-12-25").unwrap().is_none());
        let kept = copies(&super::folder(&db)).unwrap();
        assert_eq!(kept.len(), KEEP);
        assert!(kept[0].ends_with("registry-2026-12-12.db"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&kept[0]).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0);
        }

        store
            .assert_repository_opt_out("a/lost", 2, "a", "")
            .unwrap();
        assert_eq!(names(&db).len(), 2);
        drop(store);
        assert!(restore(&db, Some("2026-01-01")).is_err());
        assert!(restore(&db, Some("../../etc/a")).is_err());
        assert_eq!(names(&db).len(), 2);
        restore(&db, None).unwrap();
        assert_eq!(names(&db), ["a/kept"]);
        fs::remove_dir_all(folder).unwrap();
    }
}
