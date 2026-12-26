use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Params, Row};

use crate::error::{Error, Result};

const MIGRATIONS: &[(&str, &str)] = &[
    (
        "0001",
        include_str!("../migrations/0001_initial_schema.sql"),
    ),
    (
        "0002",
        include_str!("../migrations/0002_test_case_phase.sql"),
    ),
];

pub fn data_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(dir) = std::env::var_os("API_TESTING_MCP_DATA_DIR").filter(|d| !d.is_empty()) {
            return expand_home(PathBuf::from(dir));
        }
        // The repository root, two levels above this crate.
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2);
        if let Some(project) = project.filter(|p| p.join("Cargo.toml").is_file()) {
            return project.to_path_buf();
        }
        directories::ProjectDirs::from("", "", "api-testing-mcp")
            .map_or_else(|| PathBuf::from("."), |dirs| dirs.data_dir().to_path_buf())
    })
}

fn expand_home(path: PathBuf) -> PathBuf {
    match (path.strip_prefix("~"), directories::UserDirs::new()) {
        (Ok(rest), Some(user)) => user.home_dir().join(rest),
        _ => path,
    }
}

fn db_path() -> PathBuf {
    data_dir().join("app.db")
}

fn connect() -> Result<Connection> {
    let connection = Connection::open(db_path())?;
    connection.busy_timeout(Duration::from_secs(10))?;
    connection.pragma_update(None, "foreign_keys", true)?;
    Ok(connection)
}

pub fn read<T>(work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    transaction("BEGIN", work)
}

pub fn write<T>(work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    transaction("BEGIN IMMEDIATE", work)
}

fn transaction<T>(begin: &str, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    let connection = connect()?;
    connection.execute_batch(begin)?;
    let result = work(&connection)?;
    connection.execute_batch("COMMIT")?;
    Ok(result)
}

pub trait Table: Sized {
    const NAME: &'static str;
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self>;
}

pub fn select<T: Table>(db: &Connection, clause: &str, params: impl Params) -> Result<Vec<T>> {
    let mut statement = db.prepare_cached(&format!("SELECT * FROM {} {clause}", T::NAME))?;
    let rows = statement.query_map(params, |row| T::from_row(row))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn first<T: Table>(db: &Connection, clause: &str, params: impl Params) -> Result<Option<T>> {
    let mut statement = db.prepare_cached(&format!("SELECT * FROM {} {clause}", T::NAME))?;
    Ok(statement
        .query_row(params, |row| T::from_row(row))
        .optional()?)
}

pub fn count(db: &Connection, sql: &str, params: impl Params) -> Result<i64> {
    Ok(db.query_row(sql, params, |row| row.get(0))?)
}

pub fn init() -> Result<()> {
    std::fs::create_dir_all(data_dir())?;
    let connection = connect()?;
    connection.pragma_update(None, "foreign_keys", false)?;
    connection.execute_batch("BEGIN IMMEDIATE")?;

    let tables = count(
        &connection,
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        [],
    )?;
    let versioned = count(
        &connection,
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'alembic_version'",
        [],
    )? > 0;
    let current: Option<String> = if versioned {
        connection
            .query_row("SELECT version_num FROM alembic_version", [], |row| {
                row.get(0)
            })
            .optional()?
    } else {
        None
    };

    let applied = match &current {
        None => 0,
        Some(version) => {
            let known = MIGRATIONS.iter().position(|(name, _)| name == version);
            known.ok_or_else(|| {
                Error::Internal(format!(
                    "The database {} has schema version {version:?}, which this server does not \
                     know. It was probably made by a newer version",
                    db_path().display()
                ))
            })? + 1
        }
    };
    let pending = &MIGRATIONS[applied..];
    if let Some((head, _)) = pending.last() {
        if tables > 0 {
            back_up(&data_dir().join(format!("app.before-{head}.db")))?;
        }
        for (_, sql) in pending {
            connection.execute_batch(sql)?;
        }
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS alembic_version (
                version_num VARCHAR(32) NOT NULL,
                CONSTRAINT alembic_version_pkc PRIMARY KEY (version_num)
            );
            DELETE FROM alembic_version;",
        )?;
        connection.execute(
            "INSERT INTO alembic_version (version_num) VALUES (?)",
            [head],
        )?;
    }
    connection.execute_batch("COMMIT")?;
    Ok(())
}

fn back_up(target: &Path) -> Result<()> {
    let source = Connection::open(db_path())?;
    let mut copy = Connection::open(target)?;
    let backup = rusqlite::backup::Backup::new(&source, &mut copy)?;
    backup.run_to_completion(1000, Duration::from_millis(10), None)?;
    Ok(())
}
