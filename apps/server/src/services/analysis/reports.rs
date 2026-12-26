use rusqlite::Connection;
use serde_json::{Value, json};

use super::failures::{analyze, evidence_text};
use super::regressions::stored_regressions;
use crate::compat::{dumps_pretty, squeeze, text};
use crate::error::Result;
use crate::models::{Id, TestExecution};
use crate::schemas::{FailureAnalysis, RunFile};
use crate::services::apis::get_api;
use crate::services::export::files::{record_artifact, write_file};
use crate::services::runs::results::{
    CaseRun, CaseStatus, case_runs, environment_of, get_execution,
};
use crate::services::suites::{get_case, get_suite};

fn cell(text: &str) -> String {
    squeeze(text).replace('|', "\\|")
}

fn heading(name: &str) -> String {
    let (first, rest) = name.split_at(1);
    first.to_uppercase() + &rest.replace('_', " ")
}

fn markdown(
    db: &Connection,
    execution: &TestExecution,
    analysis: &FailureAnalysis,
    cases: &[CaseRun],
) -> Result<String> {
    let suite = get_suite(db, execution.suite_id)?;
    let environment = environment_of(db, execution)?;
    let started = execution
        .started_at
        .map(|time| format!("{} UTC", time.short()));
    let mut lines = vec![
        format!("# Test report: {}", suite.name),
        String::new(),
        format!("- API: {}", get_api(db, suite.api_id)?.name),
        format!(
            "- Environment: {} ({})",
            environment.name, environment.base_url
        ),
        format!("- Execution: {}", execution.id),
        format!("- Started: {}", started.as_deref().unwrap_or("not yet")),
        format!("- Status: {}", execution.status),
        String::new(),
        "| Total | Passed | Failed | Not run |".to_string(),
        "| --- | --- | --- | --- |".to_string(),
        format!(
            "| {} | {} | {} | {} |",
            analysis.total, analysis.passed, analysis.failed, analysis.not_run
        ),
        String::new(),
        analysis.summary.clone(),
    ];
    for category in &analysis.categories {
        let kind = if category.likely_api_defect {
            "likely API defect"
        } else {
            "likely test setup"
        };
        lines.extend([
            String::new(),
            format!(
                "## {} ({}, {}, {kind})",
                heading(category.category),
                category.count,
                category.severity
            ),
            String::new(),
            format!("{} {}", category.explanation, category.next_step),
            String::new(),
        ]);
        let cases = category.cases.iter();
        lines.extend(cases.map(|case| format!("- **{}**: {}", case.name, cell(&case.evidence))));
    }
    let regressions = stored_regressions(db, execution.id)?;
    if !regressions.is_empty() {
        lines.extend([String::new(), "## Regressions".to_string(), String::new()]);
    }
    for regression in regressions {
        lines.push(format!(
            "- **{}** {} in {}: {}",
            regression.severity,
            regression.regression_type.as_str().replace('_', " "),
            get_case(db, regression.test_case_id)?.name,
            cell(
                &regression
                    .actual_data
                    .get("detail")
                    .map(text)
                    .unwrap_or_default()
            )
        ));
    }
    lines.extend([
        String::new(),
        "## All cases".to_string(),
        String::new(),
        "| Result | Type | Time (ms) | Case |".to_string(),
        "| --- | --- | --- | --- |".to_string(),
    ]);
    lines.extend(cases.iter().map(|run| {
        format!(
            "| {} | {} | {} | {} |",
            run.status.as_str(),
            run.case.test_type,
            run.duration_ms(),
            cell(&run.case.name)
        )
    }));
    Ok(lines.join("\n") + "\n")
}

fn attribute(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#13;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#09;"),
            '\0'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => out.push('?'),
            c => out.push(c),
        }
    }
    out
}

pub fn junit_xml(db: &Connection, execution: &TestExecution, cases: &[CaseRun]) -> Result<String> {
    let suite = attribute(&get_suite(db, execution.suite_id)?.name);
    let number = |status: CaseStatus| cases.iter().filter(|run| run.status == status).count();
    let seconds = |milliseconds: i64| milliseconds as f64 / 1000.0;
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuite name=\"{suite}\" tests=\"{}\" \
         failures=\"{}\" skipped=\"{}\" time=\"{:.3}\"",
        cases.len(),
        number(CaseStatus::Failed),
        number(CaseStatus::Incomplete),
        seconds(cases.iter().map(CaseRun::duration_ms).sum()),
    );
    if cases.is_empty() {
        return Ok(xml + " />");
    }
    xml.push_str(">\n");
    for run in cases {
        let detail = match run.failure() {
            Some(failure) => Some(format!(
                "<failure message=\"{}\" />",
                attribute(&evidence_text(failure))
            )),
            None if run.status == CaseStatus::Incomplete => Some("<skipped />".to_string()),
            None => None,
        };
        xml.push_str(&format!(
            "  <testcase classname=\"{suite}\" name=\"{}\" time=\"{:.3}\"",
            attribute(&run.case.name),
            seconds(run.duration_ms())
        ));
        match detail {
            Some(detail) => xml.push_str(&format!(">\n    {detail}\n  </testcase>\n")),
            None => xml.push_str(" />\n"),
        }
    }
    Ok(xml + "</testsuite>")
}

fn json(analysis: &FailureAnalysis, cases: &[CaseRun]) -> String {
    let mut report = json!(analysis);
    let cases = cases.iter().map(|run| {
        json!({
            "test_case_id": run.case.id,
            "name": run.case.name,
            "test_type": run.case.test_type,
            "status": run.status,
            "duration_ms": run.duration_ms(),
        })
    });
    report["cases"] = cases.collect::<Value>();
    dumps_pretty(&report, true)
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum ReportFormat {
    #[default]
    Markdown,
    Junit,
    Json,
}

pub fn generate_report(db: &Connection, execution_id: Id, format: ReportFormat) -> Result<RunFile> {
    let execution = get_execution(db, execution_id)?;
    let analysis = analyze(db, execution_id)?;
    let cases = case_runs(db, &execution)?;
    let (format, artifact_type, extension, content) = match format {
        ReportFormat::Markdown => (
            "markdown",
            "report",
            "md",
            markdown(db, &execution, &analysis, &cases)?,
        ),
        ReportFormat::Junit => ("junit", "junit", "xml", junit_xml(db, &execution, &cases)?),
        ReportFormat::Json => ("json", "json", "json", json(&analysis, &cases)),
    };
    let file = write_file(&format!("{}.{extension}", execution.id), &content)?;
    record_artifact(db, execution.id, artifact_type, &file.path)?;
    Ok(RunFile {
        execution_id: execution.id,
        format,
        file,
    })
}
