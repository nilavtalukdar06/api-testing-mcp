use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};

use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::failures::evidence_text;
use crate::compat::{dumps_sorted, quoted};
use crate::db::{count, first, select};
use crate::error::Result;
use crate::models::{
    AsJson, BaselineResult, Id, Level, Phase, RegressionResult, RegressionType, StepStatus,
    TestBaseline, TestExecution, TestType,
};
use crate::schemas::{BaselineCreated, BaselineSummary, Deleted, Regression, RegressionReport};
use crate::services::runs::results::{
    CaseRun, CaseStatus, StepRun, case_runs, environment_of, get_execution,
};
use crate::services::suites::{get_case, get_suite};
use crate::services::validation::require_name;
use crate::{bail, tool_error};

const TRUNCATED_SUFFIX: &str = "... (truncated)";

fn require_finished(execution: &TestExecution) -> Result<()> {
    if execution.status.is_active() {
        bail!("That execution is still running; wait for it or stop it");
    }
    Ok(())
}

pub fn get_baseline(db: &Connection, baseline_id: Id) -> Result<TestBaseline> {
    first(db, "WHERE id = ?", [baseline_id])?
        .ok_or_else(|| tool_error!("No baseline with id {baseline_id}"))
}

pub fn create_baseline(
    db: &Connection,
    suite_id: Id,
    execution_id: Id,
    name: Option<&str>,
) -> Result<BaselineCreated> {
    let suite = get_suite(db, suite_id)?;
    let execution = get_execution(db, execution_id)?;
    if execution.suite_id != suite.id {
        bail!("That execution is not a run of this suite");
    }
    require_finished(&execution)?;

    let mut runs = case_runs(db, &execution)?;
    runs.retain(|run| run.case.phase == Phase::Test);
    let (passed, others): (Vec<_>, Vec<_>) = runs
        .into_iter()
        .partition(|run| run.status == CaseStatus::Passed);
    if passed.is_empty() {
        bail!("No test case passed in that execution, so there is nothing to keep");
    }

    let started = execution.started_at.unwrap_or(execution.created_at);
    let name = match name {
        Some(name) => require_name(name)?,
        None => format!("{} {}", suite.name, started.short()),
    };
    let baseline_id = Id::new();
    db.execute(
        "INSERT INTO test_baselines (id, suite_id, execution_id, name) VALUES (?, ?, ?, ?)",
        params![baseline_id, suite.id, execution.id, name],
    )?;
    for run in &passed {
        let steps = run.steps.iter().map(|step| {
            json!({
                "step_id": step.step.id,
                "status_code": step.result.actual_status_code,
                "body": step.response_body(),
            })
        });
        let steps: Value = steps.collect();
        let hash: String = Sha256::digest(dumps_sorted(&steps))
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let last = run
            .steps
            .last()
            .and_then(|step| step.result.actual_status_code);
        db.execute(
            "INSERT INTO baseline_results
             (id, baseline_id, test_case_id, response_hash, status_code, response_snapshot)
             VALUES (?, ?, ?, ?, ?, ?)",
            params![
                Id::new(),
                baseline_id,
                run.case.id,
                hash,
                last,
                AsJson(&json!({"steps": steps}))
            ],
        )?;
    }
    let baseline = get_baseline(db, baseline_id)?;
    Ok(BaselineCreated {
        baseline: BaselineSummary {
            baseline_id,
            name: baseline.name,
            execution_id: execution.id,
            created_at: baseline.created_at,
        },
        suite_id: suite.id,
        case_count: passed.len(),
        excluded: others.into_iter().map(|run| run.case.name).collect(),
    })
}

pub fn delete_baseline(db: &Connection, baseline_id: Id) -> Result<Deleted> {
    let baseline = get_baseline(db, baseline_id)?;
    let results = count(
        db,
        "SELECT count(*) FROM baseline_results WHERE baseline_id = ?",
        [baseline_id],
    )?;
    db.execute("DELETE FROM test_baselines WHERE id = ?", [baseline_id])?;
    Ok(Deleted {
        id: baseline.id,
        name: baseline.name,
        also_deleted: BTreeMap::from([("results", results)]),
    })
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

struct ShapeChange {
    breaking: bool,
    description: String,
}

fn shape_changes(before: &Value, after: &Value, path: &str, changes: &mut Vec<ShapeChange>) {
    let mut add = |breaking: bool, description: String| {
        changes.push(ShapeChange {
            breaking,
            description,
        })
    };
    match (before, after) {
        (Value::Null, _) | (_, Value::Null) => {}
        (Value::Object(old), Value::Object(new)) => {
            let added = new.keys().filter(|key| !old.contains_key(*key));
            for key in old.keys().chain(added) {
                let path = format!("{path}.{key}");
                match (old.get(key), new.get(key)) {
                    (Some(old), Some(new)) => shape_changes(old, new, &path, changes),
                    (Some(_), None) => changes.push(ShapeChange {
                        breaking: true,
                        description: format!("{path} was removed"),
                    }),
                    _ => changes.push(ShapeChange {
                        breaking: false,
                        description: format!("{path} was added"),
                    }),
                }
            }
        }
        (Value::Array(old), Value::Array(new)) => {
            if !old.is_empty() && !new.is_empty() {
                shape_changes(&example(old), &example(new), &format!("{path}[]"), changes);
            }
        }
        (old, new) if kind(old) != kind(new) => {
            add(true, format!("{path} was {}, now {}", kind(old), kind(new)));
        }
        _ => {}
    }
}

fn example(items: &[Value]) -> Value {
    if items.iter().all(Value::is_object) {
        let mut merged: Map<String, Value> = Map::new();
        for (key, value) in items.iter().filter_map(Value::as_object).flatten() {
            if merged.get(key).is_none_or(Value::is_null) {
                merged.insert(key.clone(), value.clone());
            }
        }
        return merged.into();
    }
    items
        .iter()
        .find(|item| !item.is_null())
        .cloned()
        .unwrap_or_default()
}

fn is_cut_off(body: &Value) -> bool {
    body.as_str()
        .is_some_and(|body| body.ends_with(TRUNCATED_SUFFIX))
}

struct Finding {
    kind: RegressionType,
    severity: Level,
    detail: String,
    expected: Value,
    actual: Value,
}

fn compare_status(run: &CaseRun, step: &StepRun, before: i64) -> Option<Finding> {
    let after = step.result.actual_status_code;
    if after == Some(before) {
        return None;
    }
    let security_gap =
        run.case.test_type == TestType::Security && after.is_some_and(|status| status < 400);
    let severity = if after.is_some_and(|status| status >= 500) || security_gap {
        Level::Critical
    } else if before < 400 {
        Level::High
    } else {
        Level::Medium
    };
    let now = after.map_or_else(|| "no response".to_string(), |status| status.to_string());
    Some(Finding {
        kind: RegressionType::StatusChange,
        severity,
        detail: format!("Status was {before}, now {now}"),
        expected: json!({"status_code": before}),
        actual: json!({"status_code": after, "error": step.result.error_message}),
    })
}

fn compare_step(
    run: &CaseRun,
    step: &StepRun,
    stored: &Value,
    notes: &mut Vec<String>,
) -> Option<Finding> {
    let before = stored["status_code"].as_i64().unwrap_or_default();
    if let Some(finding) = compare_status(run, step, before) {
        return Some(finding);
    }

    let (body_before, body_after) = (&stored["body"], step.response_body());
    if is_cut_off(body_before) || is_cut_off(&body_after) {
        notes.push(format!(
            "{}: body too large to compare its structure",
            run.case.name
        ));
    } else {
        let mut changes = Vec::new();
        shape_changes(body_before, &body_after, "body", &mut changes);
        if !changes.is_empty() {
            let breaking = changes.iter().any(|change| change.breaking);
            let listed: Vec<_> = changes
                .iter()
                .take(10)
                .map(|change| change.description.as_str())
                .collect();
            return Some(Finding {
                kind: RegressionType::SchemaChange,
                severity: if breaking { Level::High } else { Level::Low },
                detail: listed.join("; "),
                expected: json!({"body": body_before}),
                actual: json!({"body": body_after}),
            });
        }
    }
    (step.result.status == StepStatus::Failed).then(|| Finding {
        kind: RegressionType::BehaviorChange,
        severity: run.case.priority,
        detail: format!("Passed in the baseline, now fails: {}", evidence_text(step)),
        expected: json!({"status": "passed"}),
        actual: json!({"status": "failed"}),
    })
}

pub fn detect_regressions(
    db: &Connection,
    execution_id: Id,
    baseline_id: Id,
) -> Result<RegressionReport> {
    let execution = get_execution(db, execution_id)?;
    require_finished(&execution)?;
    let baseline = get_baseline(db, baseline_id)?;
    if baseline.suite_id != execution.suite_id {
        bail!("The baseline and the execution belong to different suites");
    }

    let mut notes = Vec::new();
    let original = get_execution(db, baseline.execution_id)?;
    if original.environment_id != execution.environment_id {
        notes.push(format!(
            "The baseline ran on {} and this run on {}; some differences may be expected",
            quoted(&environment_of(db, &original)?.name),
            quoted(&environment_of(db, &execution)?.name)
        ));
    }

    let runs = case_runs(db, &execution)?;
    let mut regressions = Vec::new();
    let mut not_compared = Vec::new();
    let mut compared_cases = 0;
    let stored: Vec<BaselineResult> =
        select(db, "WHERE baseline_id = ? ORDER BY rowid", [baseline.id])?;
    for stored in stored {
        let Some(run) = runs.iter().find(|run| run.case.id == stored.test_case_id) else {
            not_compared.push(get_case(db, stored.test_case_id)?.name);
            continue;
        };
        compared_cases += 1;
        for snapshot in stored.response_snapshot["steps"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let mut steps = run.steps.iter();
            let step = steps.find(|step| snapshot["step_id"] == step.step.id.to_string());
            let Some(step) = step.filter(|step| step.result.status != StepStatus::Skipped) else {
                continue;
            };
            if let Some(finding) = compare_step(run, step, snapshot, &mut notes) {
                regressions.push(Regression {
                    test_case_id: run.case.id,
                    name: run.case.name.clone(),
                    step: step.step.name.clone(),
                    kind: finding.kind,
                    severity: finding.severity,
                    detail: finding.detail,
                    expected: finding.expected,
                    actual: finding.actual,
                });
            }
        }
    }
    regressions.sort_by_key(|r| (Reverse(r.severity), r.name.clone()));

    save(db, execution.id, baseline.id, &regressions)?;
    let regressed: HashSet<_> = regressions.iter().map(|r| r.test_case_id).collect();
    Ok(RegressionReport {
        baseline_id: baseline.id,
        execution_id: execution.id,
        regressed: !regressions.is_empty(),
        compared_cases,
        regressed_cases: regressed.len(),
        regressions,
        not_compared,
        notes,
    })
}

fn save(
    db: &Connection,
    execution_id: Id,
    baseline_id: Id,
    regressions: &[Regression],
) -> Result<()> {
    db.execute(
        "DELETE FROM regression_results WHERE execution_id = ? AND baseline_id = ?",
        [execution_id, baseline_id],
    )?;
    for regression in regressions {
        let mut actual = regression.actual.clone();
        actual["step"] = json!(regression.step);
        actual["detail"] = json!(regression.detail);
        db.execute(
            "INSERT INTO regression_results
             (id, execution_id, baseline_id, test_case_id, regression_type, severity,
              expected_data, actual_data)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                Id::new(),
                execution_id,
                baseline_id,
                regression.test_case_id,
                regression.kind,
                regression.severity,
                AsJson(&regression.expected),
                AsJson(&actual),
            ],
        )?;
    }
    Ok(())
}

pub fn stored_regressions(db: &Connection, execution_id: Id) -> Result<Vec<RegressionResult>> {
    let mut found: Vec<RegressionResult> =
        select(db, "WHERE execution_id = ? ORDER BY rowid", [execution_id])?;
    found.sort_by_key(|regression| Reverse(regression.severity));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_structure_is_compared() {
        let before = json!({"id": 1, "n": null, "tags": [{"a": 1}, {"b": "x"}], "old": true});
        let after = json!({"id": "1", "n": 5, "tags": [{"a": 2, "b": 3}], "new": 1});
        let mut changes = Vec::new();
        shape_changes(&before, &after, "body", &mut changes);
        let found: Vec<_> = changes
            .iter()
            .map(|c| (c.breaking, c.description.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                (true, "body.id was number, now string"),
                (true, "body.tags[].b was string, now number"),
                (true, "body.old was removed"),
                (false, "body.new was added"),
            ]
        );
    }
}
