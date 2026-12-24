//! A copy of the SQLite database, taken at startup right before an update
//! changes it: migrations only run forward, and an older version refuses a
//! migrated database, so this copy is what lets someone go back.
//!
//! Copies live in `backups/` next to the database, one file each. A copy is
//! deleted only once an update has worked ([`update_finished`]) or by the
//! daily job, never because an update failed.
//!
//! PostgreSQL is backed up with its own tools; there Sen3 only says so.

use crate::db::DbPool;
use sqlx::migrate::Migrator;

#[cfg(feature = "sqlite")]
use chrono::{DateTime, NaiveDateTime, Utc};
#[cfg(feature = "sqlite")]
use std::path::{Path, PathBuf};
#[cfg(feature = "sqlite")]
use std::time::Duration;

/// How many copies are kept, and for how many days. `install.sh` applies the
/// same limits to its own backups.
#[cfg(feature = "sqlite")]
const KEEP: usize = 3;
#[cfg(feature = "sqlite")]
const KEEP_DAYS: i64 = 30;

/// Left free beside the copy, for the migrations' own writes.
#[cfg(feature = "sqlite")]
const HEADROOM_BYTES: i64 = 64 * 1024 * 1024;

/// `install.sh` leaves this file next to the database after it backed up the
/// whole data folder, so that the server does not copy the database again.
#[cfg(feature = "sqlite")]
const INSTALLER_BACKUP: &str = ".sen3-backed-up";

/// How long that file counts. An update that never got to start leaves it
/// behind, and by the next one the installer's backup is out of date.
#[cfg(feature = "sqlite")]
const INSTALLER_BACKUP_VALID: Duration = Duration::from_secs(60 * 60);

/// The date in a copy's name, in UTC: `rustrak-20261224-060354.db`.
#[cfg(feature = "sqlite")]
const DATE: &str = "%Y%m%d-%H%M%S";

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error(
        "Not enough disk space to save a copy of the database before this update. The copy \
         needs {needed_mib} MiB free in {dir} and there are {free_mib} MiB. Nothing was changed. \
         Free some space and start Sen3 again, go back to the version you had, or set \
         SEN3_UPDATE_BACKUP=off to update without a copy"
    )]
    NoRoom {
        dir: String,
        needed_mib: i64,
        free_mib: i64,
    },
    #[error(
        "Could not save a copy of the database in {dir} before this update: {reason}. Nothing \
         was changed. Fix that and start Sen3 again, go back to the version you had, or set \
         SEN3_UPDATE_BACKUP=off to update without a copy"
    )]
    Failed { dir: String, reason: String },
    #[error("Could not read the database's version: {0}")]
    Database(#[from] sqlx::Error),
}

/// Whether `migrator` would change this database. Not for one that is new, nor
/// for one a newer version already migrated: the migrator refuses that one
/// without touching it.
async fn will_migrate(pool: &DbPool, migrator: &Migrator) -> Result<bool, sqlx::Error> {
    #[cfg(feature = "sqlite")]
    const HAS_TABLE: &str =
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = '_sqlx_migrations')";
    #[cfg(feature = "postgres")]
    const HAS_TABLE: &str = "SELECT to_regclass('_sqlx_migrations') IS NOT NULL";
    if !sqlx::query_scalar::<_, bool>(HAS_TABLE)
        .fetch_one(pool)
        .await?
    {
        return Ok(false);
    }
    let applied: std::collections::HashSet<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations")
            .fetch_all(pool)
            .await?
            .into_iter()
            .collect();
    if applied.is_empty() || applied.iter().any(|v| !migrator.version_exists(*v)) {
        return Ok(false);
    }
    Ok(migrator
        .iter()
        .any(|m| !m.migration_type.is_down_migration() && !applied.contains(&m.version)))
}

/// Saves a copy of the database if `migrator` is about to change it, and
/// returns where. An error means the update must not go on.
#[cfg(feature = "sqlite")]
pub async fn before_update(
    pool: &DbPool,
    migrator: &Migrator,
    enabled: bool,
) -> Result<Option<PathBuf>, BackupError> {
    if !will_migrate(pool, migrator).await? {
        return Ok(None);
    }
    let Some(database) = database_file(pool).await? else {
        return Ok(None);
    };
    if !enabled {
        log::warn!("SEN3_UPDATE_BACKUP is off: updating the database without saving a copy first");
        return Ok(None);
    }
    if installer_backed_up(&database) {
        log::info!("The install script has just backed up the data, so no second copy is made");
        return Ok(None);
    }
    let copies = Copies::of(&database);
    let failed = |reason: String| BackupError::Failed {
        dir: copies.dir.display().to_string(),
        reason,
    };

    // A container restarting on a failed update comes by here every time.
    // Its database is still the one the last copy was made of.
    if let Some((_, last)) = copies.newest_first().into_iter().next()
        && unchanged_since(pool, &database, &last).await?
    {
        log::info!("The database is already saved in {}", last.display());
        return Ok(Some(last));
    }

    copies.create_dir().map_err(|e| failed(e.to_string()))?;
    let bytes: i64 = sqlx::query_scalar(
        "SELECT page_count * page_size FROM pragma_page_count, pragma_page_size",
    )
    .fetch_one(pool)
    .await?;
    let target = copies.new_path(Utc::now());
    check_room(
        &copies.dir,
        bytes,
        crate::db::maintenance::free_disk_bytes(&target),
    )?;

    log::info!(
        "Saving a copy of the database before updating it ({} MiB)...",
        mib(bytes)
    );
    let copied = tokio::task::spawn_blocking({
        let (database, target) = (database.clone(), target.clone());
        move || copy(&database, &target)
    })
    .await
    .map_err(|e| failed(e.to_string()))?;
    copied.map_err(|e| failed(e.to_string()))?;
    log::info!("Saved the database in {}", target.display());
    Ok(Some(target))
}

/// Sen3 cannot copy a PostgreSQL server's database: a consistent dump takes
/// `pg_dump` of the server's own version, which the image does not carry.
#[cfg(feature = "postgres")]
pub async fn before_update(
    pool: &DbPool,
    migrator: &Migrator,
    enabled: bool,
) -> Result<Option<std::path::PathBuf>, BackupError> {
    if enabled && will_migrate(pool, migrator).await? {
        log::warn!(
            "This update changes the database, and Sen3 does not back up PostgreSQL. To be able \
             to go back, run pg_dump before each update"
        );
    }
    Ok(None)
}

/// Tidies up once the migrations are done and there is nothing to go back
/// from: the old copies, and the installer's note.
pub async fn update_finished(pool: &DbPool) {
    #[cfg(feature = "sqlite")]
    match database_file(pool).await {
        Ok(Some(database)) => {
            let _ = std::fs::remove_file(database.with_file_name(INSTALLER_BACKUP));
            Copies::of(&database).prune(Utc::now());
        }
        Ok(None) => {}
        Err(e) => log::warn!("Could not clean up old database copies: {e}"),
    }
    #[cfg(feature = "postgres")]
    let _ = pool;
}

/// Deletes the copies past their limits, returning how many. For the daily
/// job: an install that is never updated again still lets go of its copies.
#[cfg(feature = "sqlite")]
pub async fn prune(pool: &DbPool, now: DateTime<Utc>) -> Result<usize, sqlx::Error> {
    Ok(database_file(pool)
        .await?
        .map_or(0, |database| Copies::of(&database).prune(now)))
}

/// The database's file, `None` when it is in memory.
#[cfg(feature = "sqlite")]
async fn database_file(pool: &DbPool) -> Result<Option<PathBuf>, sqlx::Error> {
    let file: String =
        sqlx::query_scalar("SELECT file FROM pragma_database_list WHERE name = 'main'")
            .fetch_one(pool)
            .await?;
    Ok((!file.is_empty()).then(|| PathBuf::from(file)))
}

#[cfg(feature = "sqlite")]
fn installer_backed_up(database: &Path) -> bool {
    std::fs::metadata(database.with_file_name(INSTALLER_BACKUP))
        .and_then(|m| m.modified())
        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age < INSTALLER_BACKUP_VALID))
}

/// Rounded up, so the space a message asks for is enough.
#[cfg(feature = "sqlite")]
fn mib(bytes: i64) -> i64 {
    (bytes + 1024 * 1024 - 1) / (1024 * 1024)
}

/// The copies of one database.
#[cfg(feature = "sqlite")]
struct Copies {
    dir: PathBuf,
    /// The database's file name without its extension. Part of each copy's
    /// name, so two databases in one folder keep their copies apart.
    stem: String,
}

#[cfg(feature = "sqlite")]
impl Copies {
    fn of(database: &Path) -> Self {
        Self {
            dir: database.with_file_name("backups"),
            stem: database
                .file_stem()
                .map_or_else(String::new, |s| s.to_string_lossy().into_owned()),
        }
    }

    /// Readable by the server's user alone: a copy holds everything the
    /// database does.
    fn create_dir(&self) -> std::io::Result<()> {
        let mut dir = std::fs::DirBuilder::new();
        dir.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
        dir.create(&self.dir)
    }

    fn new_path(&self, mut now: DateTime<Utc>) -> PathBuf {
        loop {
            let name = format!("{}-{}.db", self.stem, now.format(DATE));
            let path = self.dir.join(name);
            if !path.exists() {
                return path;
            }
            now += chrono::Duration::seconds(1);
        }
    }

    /// Only files named as [`Self::new_path`] names them: anything else in
    /// the folder is someone's own.
    fn newest_first(&self) -> Vec<(NaiveDateTime, PathBuf)> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut copies: Vec<_> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name();
                let date = name
                    .to_str()?
                    .strip_prefix(&self.stem)?
                    .strip_prefix('-')?
                    .strip_suffix(".db")?;
                Some((
                    NaiveDateTime::parse_from_str(date, DATE).ok()?,
                    entry.path(),
                ))
            })
            .collect();
        copies.sort_unstable_by(|a, b| b.cmp(a));
        copies
    }

    fn prune(&self, now: DateTime<Utc>) -> usize {
        let oldest = now.naive_utc() - chrono::Duration::days(KEEP_DAYS);
        let mut deleted = 0;
        for (i, (date, path)) in self.newest_first().into_iter().enumerate() {
            if i < KEEP && date > oldest {
                continue;
            }
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    log::info!("Deleted the old database copy {}", path.display());
                    deleted += 1;
                }
                Err(e) => log::warn!("Could not delete {}: {e}", path.display()),
            }
        }
        deleted
    }
}

/// Refuses a copy that would not fit. Unknown free space is no reason to: the
/// copy itself fails if the disk is full.
#[cfg(feature = "sqlite")]
fn check_room(dir: &Path, bytes: i64, free: Option<i64>) -> Result<(), BackupError> {
    let needed = bytes + HEADROOM_BYTES;
    match free {
        Some(free) if free < needed => Err(BackupError::NoRoom {
            dir: dir.display().to_string(),
            needed_mib: mib(needed),
            free_mib: free / (1024 * 1024),
        }),
        _ => Ok(()),
    }
}

/// Whether the database still holds exactly what `copy` does. The first 100
/// bytes, SQLite's header, are left out: a copy gets counters of its own.
#[cfg(feature = "sqlite")]
async fn unchanged_since(pool: &DbPool, database: &Path, copy: &Path) -> Result<bool, sqlx::Error> {
    // Into the file with whatever is in the write-ahead log, or it would be
    // missing from the comparison.
    let (busy, _, _): (i64, i64, i64) = sqlx::query_as("PRAGMA wal_checkpoint(TRUNCATE)")
        .fetch_one(pool)
        .await?;
    let mut wal = database.as_os_str().to_owned();
    wal.push("-wal");
    if busy != 0 || std::fs::metadata(&wal).is_ok_and(|m| m.len() > 0) {
        return Ok(false);
    }
    let (database, copy) = (database.to_owned(), copy.to_owned());
    let same = tokio::task::spawn_blocking(move || same_after_header(&database, &copy)).await;
    // Unreadable is not the same: a new copy settles it.
    Ok(matches!(same, Ok(Ok(true))))
}

#[cfg(feature = "sqlite")]
fn same_after_header(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::io::{BufRead, BufReader, Seek, SeekFrom};
    let (a, b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let mut a = BufReader::with_capacity(1024 * 1024, a);
    let mut b = BufReader::with_capacity(1024 * 1024, b);
    a.seek(SeekFrom::Start(100))?;
    b.seek(SeekFrom::Start(100))?;
    loop {
        let (left, right) = (a.fill_buf()?, b.fill_buf()?);
        let n = left.len().min(right.len());
        if n == 0 {
            return Ok(left.is_empty() && right.is_empty());
        }
        if left[..n] != right[..n] {
            return Ok(false);
        }
        a.consume(n);
        b.consume(n);
    }
}

/// Copies `database` to `target` with SQLite's online backup: one consistent
/// state, the write-ahead log included, also while another process writes. It
/// goes to a `.part` file first, so a file named as a copy is a whole one.
#[cfg(feature = "sqlite")]
fn copy(database: &Path, target: &Path) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let part = target.with_extension("part");
    let written = write_copy(database, &part).and_then(|()| {
        std::fs::rename(&part, target)?;
        // The rename has to survive a power loss before migrations start.
        #[cfg(unix)]
        if let Some(dir) = target.parent() {
            std::fs::File::open(dir)?.sync_all()?;
        }
        Ok(())
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

#[cfg(feature = "sqlite")]
fn write_copy(
    database: &Path,
    part: &Path,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    use rusqlite::backup::{Backup, StepResult};
    use rusqlite::{Connection, OpenFlags};

    // SQLite takes an empty file for a new database; made here for its mode.
    let mut file = std::fs::OpenOptions::new();
    file.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    let file = file.open(part)?;

    let from = Connection::open_with_flags(
        database,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    from.busy_timeout(crate::db::SQLITE_BUSY_TIMEOUT)?;
    let mut to = Connection::open(part)?;
    // A copy cut short is thrown away, so it needs no journal.
    to.pragma_update(None, "journal_mode", "OFF")?;
    // Every page in one step: between two, another writer would restart it.
    match Backup::new(&from, &mut to)?.step(-1)? {
        StepResult::Done => {}
        other => return Err(format!("the database is in use ({other:?})").into()),
    }
    to.close().map_err(|(_, e)| e)?;
    file.sync_all()?;
    Ok(())
}

#[cfg(all(test, feature = "sqlite"))]
mod tests {
    use super::*;
    use crate::config::DatabaseConfig;
    use crate::db::MIGRATOR;
    use sqlx::migrate::Migration;

    async fn open(dir: &Path) -> DbPool {
        crate::db::create_pool(&DatabaseConfig {
            url: format!("sqlite://{}", dir.join("rustrak.db").display()),
            ..DatabaseConfig::default()
        })
        .await
        .unwrap()
    }

    fn versions() -> Vec<i64> {
        let mut versions: Vec<i64> = MIGRATOR.iter().map(|m| m.version).collect();
        versions.sort_unstable();
        versions.dedup();
        versions
    }

    /// A database `behind` migrations short of this version, with a row in it.
    async fn older(dir: &Path, behind: usize) -> DbPool {
        let pool = open(dir).await;
        let versions = versions();
        MIGRATOR
            .run_to(versions[versions.len() - 1 - behind], &pool)
            .await
            .unwrap();
        note(&pool, "before").await;
        pool
    }

    async fn note(pool: &DbPool, text: &str) {
        sqlx::query("CREATE TABLE IF NOT EXISTS note (text TEXT)")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO note VALUES ($1)")
            .bind(text)
            .execute(pool)
            .await
            .unwrap();
    }

    async fn notes(pool: &DbPool) -> Vec<String> {
        sqlx::query_scalar("SELECT text FROM note")
            .fetch_all(pool)
            .await
            .unwrap()
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir.join("backups"))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().into_string().unwrap())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[tokio::test]
    async fn copies_the_database_before_an_update_and_the_copy_restores() {
        let dir = tempfile::tempdir().unwrap();
        let pool = older(dir.path(), 1).await;

        let copy = before_update(&pool, &MIGRATOR, true)
            .await
            .unwrap()
            .expect("a copy");
        MIGRATOR.run(&pool).await.unwrap();
        note(&pool, "after").await;
        update_finished(&pool).await;
        pool.close().await;
        assert_eq!(
            files(dir.path()),
            [copy.file_name().unwrap().to_str().unwrap()]
        );

        // Restored the way the docs say.
        let database = dir.path().join("rustrak.db");
        std::fs::copy(&copy, &database).unwrap();
        let _ = std::fs::remove_file(dir.path().join("rustrak.db-wal"));
        let _ = std::fs::remove_file(dir.path().join("rustrak.db-shm"));
        let pool = open(dir.path()).await;
        assert_eq!(notes(&pool).await, ["before"]);
        let check: String = sqlx::query_scalar("PRAGMA integrity_check")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(check, "ok");
        // The version it had before, so the older release takes it.
        let versions = versions();
        MIGRATOR
            .run_to(versions[versions.len() - 2], &pool)
            .await
            .unwrap();
        assert!(will_migrate(&pool, &MIGRATOR).await.unwrap());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn only_the_owner_can_read_a_copy() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let pool = older(dir.path(), 1).await;
        let copy = before_update(&pool, &MIGRATOR, true)
            .await
            .unwrap()
            .unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&copy), 0o600);
        assert_eq!(mode(copy.parent().unwrap()), 0o700);
    }

    #[tokio::test]
    async fn makes_no_copy_when_nothing_would_change() {
        let dir = tempfile::tempdir().unwrap();
        // New.
        let pool = open(dir.path()).await;
        assert_eq!(before_update(&pool, &MIGRATOR, true).await.unwrap(), None);
        // Up to date.
        MIGRATOR.run(&pool).await.unwrap();
        assert_eq!(before_update(&pool, &MIGRATOR, true).await.unwrap(), None);
        // From a newer version, which the migrator refuses.
        let versions = versions();
        let older = Migrator::with_migrations(
            MIGRATOR
                .iter()
                .filter(|m| m.version < versions[versions.len() - 1])
                .cloned()
                .collect(),
        );
        assert_eq!(before_update(&pool, &older, true).await.unwrap(), None);
        assert!(older.run(&pool).await.is_err());
        // Switched off.
        let dir = tempfile::tempdir().unwrap();
        let pool = self::older(dir.path(), 1).await;
        assert_eq!(before_update(&pool, &MIGRATOR, false).await.unwrap(), None);
        assert!(files(dir.path()).is_empty());
    }

    /// A container that restarts on a failing migration.
    #[tokio::test]
    async fn a_failing_update_keeps_one_copy_and_deletes_none() {
        let dir = tempfile::tempdir().unwrap();
        let pool = older(dir.path(), 0).await;
        let mut migrations: Vec<Migration> = MIGRATOR.iter().cloned().collect();
        let mut broken = migrations.last().unwrap().clone();
        broken.version += 1;
        broken.migration_type = sqlx::migrate::MigrationType::ReversibleUp;
        broken.sql = sqlx::SqlStr::from_static(
            "CREATE TABLE half (x); INSERT INTO half VALUES (1); SELECT * FROM missing_table;",
        );
        migrations.push(broken);
        let failing = Migrator::with_migrations(migrations);
        pool.close().await;

        let mut copies = Vec::new();
        for _ in 0..4 {
            let pool = open(dir.path()).await;
            copies.push(before_update(&pool, &failing, true).await.unwrap().unwrap());
            assert!(failing.run(&pool).await.is_err());
            pool.close().await;
        }
        copies.dedup();
        assert_eq!(copies.len(), 1);
        assert_eq!(files(dir.path()).len(), 1);

        // Back on the old version for a while: what it stored is not in the
        // copy, so the next try makes another.
        let pool = open(dir.path()).await;
        note(&pool, "between").await;
        let next = before_update(&pool, &failing, true).await.unwrap().unwrap();
        assert_ne!(next, copies[0]);
        assert_eq!(files(dir.path()).len(), 2);
    }

    #[tokio::test]
    async fn stops_before_the_update_when_the_copy_cannot_be_written() {
        let dir = tempfile::tempdir().unwrap();
        let pool = older(dir.path(), 1).await;
        std::fs::write(dir.path().join("backups"), "in the way").unwrap();
        let error = before_update(&pool, &MIGRATOR, true).await.unwrap_err();
        assert!(matches!(error, BackupError::Failed { .. }), "{error}");
    }

    #[test]
    fn says_how_much_space_a_copy_needs() {
        let gib = 1024 * 1024 * 1024;
        let dir = Path::new("/data/backups");
        assert!(check_room(dir, gib, Some(2 * gib)).is_ok());
        assert!(check_room(dir, gib, None).is_ok());
        let error = check_room(dir, gib, Some(gib)).unwrap_err().to_string();
        assert!(
            error.contains("needs 1088 MiB free in /data/backups and there are 1024 MiB"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn trusts_the_installers_backup_for_an_hour() {
        let dir = tempfile::tempdir().unwrap();
        let pool = older(dir.path(), 1).await;
        let note = dir.path().join(INSTALLER_BACKUP);
        std::fs::write(&note, "").unwrap();
        assert_eq!(before_update(&pool, &MIGRATOR, true).await.unwrap(), None);

        let old = std::time::SystemTime::now() - 2 * INSTALLER_BACKUP_VALID;
        let file = std::fs::File::options().write(true).open(&note).unwrap();
        file.set_modified(old).unwrap();
        assert!(
            before_update(&pool, &MIGRATOR, true)
                .await
                .unwrap()
                .is_some()
        );

        update_finished(&pool).await;
        assert!(!note.exists());
    }

    #[tokio::test]
    async fn keeps_the_three_newest_for_thirty_days() {
        let dir = tempfile::tempdir().unwrap();
        let pool = open(dir.path()).await;
        let backups = dir.path().join("backups");
        std::fs::create_dir(&backups).unwrap();
        for name in [
            "rustrak-20261101-000000.db",
            "rustrak-20261210-000000.db",
            "rustrak-20261211-000000.db",
            "rustrak-20261212-000000.db",
            "rustrak-20261213-000000.db",
            // Not ours to delete.
            "other-20200101-000000.db",
            "rustrak-mine.db",
        ] {
            std::fs::write(backups.join(name), "").unwrap();
        }
        let at = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        assert_eq!(prune(&pool, at("2026-12-24T00:00:00Z")).await.unwrap(), 2);
        assert_eq!(
            files(dir.path()),
            [
                "other-20200101-000000.db",
                "rustrak-20261211-000000.db",
                "rustrak-20261212-000000.db",
                "rustrak-20261213-000000.db",
                "rustrak-mine.db",
            ]
        );
        assert_eq!(prune(&pool, at("2027-01-11T12:00:00Z")).await.unwrap(), 2);
        assert_eq!(files(dir.path())[1], "rustrak-20261213-000000.db");
    }
}
