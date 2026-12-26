use std::path::PathBuf;

use rusqlite::{Connection, params};

use crate::compat::{head, length};
use crate::db::{count, data_dir};
use crate::error::Result;
use crate::models::Id;
use crate::schemas::ExportedFile;

const MAX_RETURNED: usize = 20_000;

pub fn reports_dir() -> PathBuf {
    data_dir().join("reports")
}

pub fn write_file(filename: &str, content: &str) -> Result<ExportedFile> {
    std::fs::create_dir_all(reports_dir())?;
    let path = reports_dir().join(filename);
    std::fs::write(&path, content)?;
    Ok(ExportedFile {
        path: path.to_string_lossy().into_owned(),
        content: head(content, MAX_RETURNED).to_string(),
        content_truncated: length(content) > MAX_RETURNED,
    })
}

pub fn record_artifact(
    db: &Connection,
    execution_id: Id,
    artifact_type: &str,
    path: &str,
) -> Result<()> {
    let known = count(
        db,
        "SELECT count(*) FROM execution_artifacts
         WHERE execution_id = ? AND artifact_type = ? AND storage_path = ?",
        params![execution_id, artifact_type, path],
    )?;
    if known == 0 {
        db.execute(
            "INSERT INTO execution_artifacts (id, execution_id, artifact_type, storage_path)
             VALUES (?, ?, ?, ?)",
            params![Id::new(), execution_id, artifact_type, path],
        )?;
    }
    Ok(())
}
