use std::collections::BTreeSet;
use std::path::PathBuf;

use chrono::{DateTime, Days, Utc};
use rusqlite::{Connection, params};

use super::apis::get_api;
use super::export::files::reports_dir;
use super::runs::results::environment_of;
use super::suites::get_suite;
use crate::db::{count, select};
use crate::error::Result;
use crate::models::{Id, TestExecution, Time};
use crate::schemas::{HistoryCleared, TestExecutionSummary};

pub fn list_test_executions(
    db: &Connection,
    api_id: Id,
    suite_id: Option<Id>,
    limit: i64,
) -> Result<Vec<TestExecutionSummary>> {
    get_api(db, api_id)?;
    let executions: Vec<TestExecution> = select(
        db,
        "WHERE suite_id IN (SELECT id FROM test_suites WHERE api_id = ?1)
         AND (?2 IS NULL OR suite_id = ?2)
         ORDER BY created_at DESC, started_at DESC LIMIT ?3",
        params![api_id, suite_id, limit],
    )?;
    executions
        .into_iter()
        .map(|execution| {
            let baselines = count(
                db,
                "SELECT count(*) FROM test_baselines WHERE execution_id = ?",
                [execution.id],
            )?;
            Ok(TestExecutionSummary {
                execution_id: execution.id,
                suite_id: execution.suite_id,
                suite_name: get_suite(db, execution.suite_id)?.name,
                environment: environment_of(db, &execution)?.name,
                status: execution.status,
                total: execution.total_tests,
                passed: execution.passed_tests,
                failed: execution.failed_tests,
                started_at: execution.started_at,
                is_baseline: baselines > 0,
            })
        })
        .collect()
}

pub fn clear_history(
    db: &Connection,
    older_than_days: u64,
    api_id: Option<Id>,
) -> Result<HistoryCleared> {
    if let Some(api_id) = api_id {
        get_api(db, api_id)?;
    }
    let cutoff = Utc::now()
        .naive_utc()
        .checked_sub_days(Days::new(older_than_days));
    let cutoff = Time(cutoff.unwrap_or(DateTime::UNIX_EPOCH.naive_utc()));
    let selected = "created_at < ?1 AND status NOT IN ('pending', 'running')
        AND (?2 IS NULL OR suite_id IN (SELECT id FROM test_suites WHERE api_id = ?2))";
    let in_baseline = "id IN (SELECT execution_id FROM test_baselines)";
    let old = format!("{selected} AND NOT {in_baseline}");
    let given = params![cutoff, api_id];

    let kept_for_baselines = count(
        db,
        &format!("SELECT count(*) FROM test_executions WHERE {selected} AND {in_baseline}"),
        given,
    )?;
    let paths: BTreeSet<String> = db
        .prepare(&format!(
            "SELECT storage_path FROM execution_artifacts
             WHERE execution_id IN (SELECT id FROM test_executions WHERE {old})"
        ))?
        .query_map(given, |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let test_executions = db.execute(&format!("DELETE FROM test_executions WHERE {old}"), given)?;
    let request_executions = db.execute(
        "DELETE FROM request_executions WHERE created_at < ?1 AND (?2 IS NULL OR api_id = ?2)",
        given,
    )?;

    let mut report_files = 0;
    for path in paths.into_iter().map(PathBuf::from) {
        if path.parent() == Some(&reports_dir()) && path.is_file() {
            std::fs::remove_file(path)?;
            report_files += 1;
        }
    }
    Ok(HistoryCleared {
        test_executions,
        request_executions,
        report_files,
        kept_for_baselines,
    })
}
