use rusqlite::Connection;
use serde_json::{Value, json};

use super::files::{record_artifact, write_file};
use crate::compat::dumps_pretty;
use crate::error::Result;
use crate::models::Id;
use crate::schemas::RunFile;
use crate::services::analysis::failures::step_detail;
use crate::services::analysis::reports::junit_xml;
use crate::services::runs::results::{case_runs, environment_of, get_execution};
use crate::services::suites::get_suite;

#[derive(Clone, Copy, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum ExportFormat {
    Json,
    Junit,
}

pub fn export_results(db: &Connection, execution_id: Id, format: ExportFormat) -> Result<RunFile> {
    let execution = get_execution(db, execution_id)?;
    let cases = case_runs(db, &execution)?;
    let (format, filename, content) = match format {
        ExportFormat::Junit => (
            "junit",
            format!("{}.xml", execution.id),
            junit_xml(db, &execution, &cases)?,
        ),
        ExportFormat::Json => {
            let cases = cases.into_iter().map(|run| {
                json!({
                    "test_case_id": run.case.id,
                    "name": run.case.name,
                    "test_type": run.case.test_type,
                    "priority": run.case.priority,
                    "status": run.status,
                    "duration_ms": run.duration_ms(),
                    "steps": run.steps.into_iter().map(step_detail).collect::<Vec<_>>(),
                })
            });
            let results = json!({
                "execution_id": execution.id,
                "suite": get_suite(db, execution.suite_id)?.name,
                "environment": environment_of(db, &execution)?.name,
                "status": execution.status,
                "total": execution.total_tests,
                "passed": execution.passed_tests,
                "failed": execution.failed_tests,
                "started_at": execution.started_at,
                "completed_at": execution.completed_at,
                "test_cases": cases.collect::<Value>(),
            });
            (
                "json",
                format!("{}.results.json", execution.id),
                dumps_pretty(&results, true),
            )
        }
    };
    let file = write_file(&filename, &content)?;
    record_artifact(db, execution.id, format, &file.path)?;
    Ok(RunFile {
        execution_id: execution.id,
        format,
        file,
    })
}
