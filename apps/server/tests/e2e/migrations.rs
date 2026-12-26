use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use regex::Regex;
use rusqlite::Connection;

use crate::support::{DataDir, count, rows, server, tables, test_data};

const VERSION: &str = "0002";

fn start_and_stop(root: &Path) -> Output {
    server(root).output().unwrap()
}

fn start(root: &Path) {
    let done = start_and_stop(root);
    assert!(done.status.success(), "{done:?}");
    assert!(done.stdout.is_empty(), "stdout belongs to the MCP protocol");
}

fn version(db: &Connection) -> String {
    assert_eq!(count(db, "alembic_version"), 1);
    db.query_row("SELECT version_num FROM alembic_version", [], |row| {
        row.get(0)
    })
    .unwrap()
}

fn layout(db: &Connection) -> BTreeMap<String, BTreeSet<String>> {
    let check = Regex::new(r"CONSTRAINT (\w+ CHECK \(.*?\)\))").unwrap();
    let describe = |table: String| {
        let mut parts = BTreeSet::new();
        for column in rows(db, &format!("PRAGMA table_info('{table}')")) {
            parts.insert(format!("column {:?}", &column[1..]));
        }
        for key in rows(db, &format!("PRAGMA foreign_key_list('{table}')")) {
            parts.insert(format!("foreign key {:?}", &key[2..7]));
        }
        let indexes = format!(
            r#"SELECT iif(origin = 'c', name, ''), "unique",
                      (SELECT group_concat(name) FROM pragma_index_info(list.name))
               FROM pragma_index_list('{table}') AS list"#
        );
        for index in rows(db, &indexes) {
            parts.insert(format!("index {index:?}"));
        }
        let sql: String = db
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name = ?",
                [&table],
                |row| row.get(0),
            )
            .unwrap();
        for found in check.captures_iter(&sql) {
            parts.insert(format!("check {}", &found[1]));
        }
        (table, parts)
    };
    tables(db).into_iter().map(describe).collect()
}

fn assert_up_to_date(root: &DataDir) {
    start(root);
    start(root);
    let expected = Connection::open_in_memory().unwrap();
    expected
        .execute_batch(&fs::read_to_string(test_data("schema.sql")).unwrap())
        .unwrap();
    let db = root.database();
    let (found, wanted) = (layout(&db), layout(&expected));
    assert!(wanted.len() > 15);
    assert!(
        wanted
            .values()
            .flatten()
            .any(|part| part.starts_with("check "))
    );
    assert_eq!(found, wanted);
    assert_eq!(version(&db), VERSION);
    assert!(rows(&db, "PRAGMA foreign_key_check").is_empty());
}

fn backups(root: &Path) -> Vec<PathBuf> {
    let files = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path());
    files
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("app.before-")
        })
        .collect()
}

#[test]
fn new_database() {
    let root = DataDir::new();
    assert_up_to_date(&root);
    assert!(backups(&root).is_empty());
}

#[test]
fn database_from_before_migrations() {
    let root = DataDir::new();
    start(&root);
    root.database()
        .execute_batch(
            "DROP TABLE alembic_version;
             DROP TABLE request_executions;
             ALTER TABLE test_cases DROP COLUMN phase;
             CREATE TABLE examples (id INTEGER PRIMARY KEY, name VARCHAR NOT NULL);
             INSERT INTO workspaces (id, name, slug) VALUES ('a1', 'Kept', 'kept');",
        )
        .unwrap();
    assert_up_to_date(&root);
    assert_eq!(count(&root.database(), "workspaces WHERE name = 'Kept'"), 1);
    let backups = backups(&root);
    assert_eq!(backups, [root.join(format!("app.before-{VERSION}.db"))]);
    assert_eq!(
        count(&Connection::open(&backups[0]).unwrap(), "examples"),
        0
    );
}

#[test]
fn database_from_a_newer_server() {
    let root = DataDir::new();
    start(&root);
    let db = root.database();
    db.execute("UPDATE alembic_version SET version_num = '9999'", [])
        .unwrap();
    let done = start_and_stop(&root);
    assert!(!done.status.success());
    assert!(String::from_utf8_lossy(&done.stderr).contains("9999"));
    assert_eq!(version(&db), "9999");
}

#[test]
fn two_servers_starting_together() {
    let root = DataDir::new();
    let both = [(); 2].map(|_| server(&root).spawn().unwrap());
    for mut child in both {
        assert!(child.wait().unwrap().success());
    }
}
