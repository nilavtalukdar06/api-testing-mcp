use std::collections::{BTreeMap, HashSet};

use indexmap::IndexMap;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::apis::get_api;
use super::generation::drafts::required_variables;
use super::validation::require_name;
use crate::compat::{dumps, quoted};
use crate::db::{count, first, select};
use crate::error::Result;
use crate::models::{Api, AsJson, Assertion, Id, Level, Phase, TestCase, TestSuite, TestType};
use crate::schemas::{
    AssertionSpec, BaselineSummary, Deleted, StepSpec, TestCaseBody, TestCaseDetails, TestCaseSpec,
    TestCaseSummary, TestSuiteSummary,
};
use crate::{bail, tool_error};

pub fn get_suite(db: &Connection, suite_id: Id) -> Result<TestSuite> {
    first(db, "WHERE id = ?", [suite_id])?
        .ok_or_else(|| tool_error!("No test suite with id {suite_id}"))
}

pub fn get_case(db: &Connection, test_case_id: Id) -> Result<TestCase> {
    first(db, "WHERE id = ?", [test_case_id])?.ok_or_else(|| {
        tool_error!("No test case with id {test_case_id}; list_test_suites shows the IDs")
    })
}

fn require_idle(db: &Connection, suite_id: Id) -> Result<()> {
    let running: Option<Id> = db
        .query_row(
            "SELECT id FROM test_executions
             WHERE suite_id = ? AND status IN ('pending', 'running')",
            [suite_id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(running) = running {
        bail!(
            "Execution {running} of this suite is still running; wait for it, or use \
             stop_test_execution"
        );
    }
    Ok(())
}

fn check_endpoints<'a>(
    db: &Connection,
    api: &Api,
    steps: impl IntoIterator<Item = &'a StepSpec>,
) -> Result<()> {
    let endpoint_ids: HashSet<_> = steps
        .into_iter()
        .filter_map(|step| step.endpoint_id)
        .collect();
    for endpoint_id in endpoint_ids {
        let known = count(
            db,
            "SELECT count(*) FROM endpoints e JOIN api_specs s ON s.id = e.api_spec_id
             WHERE e.id = ? AND s.api_id = ?",
            [endpoint_id, api.id],
        )?;
        if known == 0 {
            bail!(
                "API {} has no endpoint with id {endpoint_id}",
                quoted(&api.name)
            );
        }
    }
    Ok(())
}

fn set_steps(db: &Connection, case_id: Id, specs: &[StepSpec]) -> Result<()> {
    let case = get_case(db, case_id)?;
    let steps = case.steps(db)?;
    let assertions = case.assertions(db)?;
    for step in steps.iter().skip(specs.len()) {
        db.execute("DELETE FROM test_steps WHERE id = ?", [step.id])?;
    }

    for (number, spec) in specs.iter().enumerate() {
        let step_id = match steps.get(number) {
            Some(step) => step.id,
            None => {
                let id = Id::new();
                db.execute(
                    "INSERT INTO test_steps (id, test_case_id, step_order, name, request_config)
                     VALUES (?, ?, ?, '', '{}')",
                    params![id, case_id, number as i64],
                )?;
                id
            }
        };
        let extract = match spec.extract.is_empty() {
            true => Value::Null,
            false => spec.extract.clone().into(),
        };
        db.execute(
            "UPDATE test_steps SET name = ?, endpoint_id = ?, request_config = ?,
             extract_variables = ?, timeout_ms = ? WHERE id = ?",
            params![
                spec.name,
                spec.endpoint_id,
                AsJson(&json!(spec.request)),
                AsJson(&extract),
                spec.timeout_ms,
                step_id
            ],
        )?;

        let mut wanted: Vec<_> = spec.assertions.iter().collect();
        for old in assertions
            .iter()
            .filter(|old| old.test_step_id == Some(step_id))
        {
            let same = wanted.iter().position(|new| {
                new.field == old.field
                    && new.operator == old.operator
                    && dumps(&new.expected) == dumps(&old.expected_value)
            });
            match same {
                Some(index) => drop(wanted.remove(index)),
                None => drop(db.execute("DELETE FROM assertions WHERE id = ?", [old.id])?),
            }
        }
        for assertion in wanted {
            db.execute(
                "INSERT INTO assertions
                 (id, test_case_id, test_step_id, field, operator, expected_value)
                 VALUES (?, ?, ?, ?, ?, ?)",
                params![
                    Id::new(),
                    case_id,
                    step_id,
                    assertion.field,
                    assertion.operator,
                    AsJson(&assertion.expected)
                ],
            )?;
        }
    }

    let endpoint_id = specs[0].endpoint_id;
    let one = specs.iter().all(|spec| spec.endpoint_id == endpoint_id);
    db.execute(
        "UPDATE test_cases SET endpoint_id = ? WHERE id = ?",
        params![endpoint_id.filter(|_| one), case_id],
    )?;
    Ok(())
}

fn add_cases(db: &Connection, suite: &TestSuite, cases: &[TestCaseSpec]) -> Result<()> {
    if cases.iter().any(|case| case.api_id != suite.api_id) {
        bail!("All test cases in a suite must belong to the same API");
    }
    let api = get_api(db, suite.api_id)?;
    check_endpoints(db, &api, cases.iter().flat_map(|case| &case.steps))?;
    let next = count(
        db,
        "SELECT coalesce(max(execution_order), -1) + 1 FROM test_cases WHERE suite_id = ?",
        [suite.id],
    )?;
    for (order, case) in (next..).zip(cases) {
        let id = Id::new();
        db.execute(
            "INSERT INTO test_cases
             (id, suite_id, name, description, test_type, priority, phase, execution_order,
              is_enabled)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1)",
            params![
                id,
                suite.id,
                case.name,
                case.description,
                case.test_type,
                case.priority,
                case.phase,
                order
            ],
        )?;
        set_steps(db, id, &case.steps)?;
    }
    Ok(())
}

pub fn save_test_suite(
    db: &Connection,
    name: &str,
    cases: &[TestCaseSpec],
) -> Result<TestSuiteSummary> {
    let name = require_name(name)?;
    let api = get_api(db, cases[0].api_id)?;
    let taken = count(
        db,
        "SELECT count(*) FROM test_suites WHERE api_id = ? AND name = ?",
        params![api.id, name],
    )?;
    if taken > 0 {
        bail!(
            "API {} already has a test suite named {}",
            quoted(&api.name),
            quoted(&name)
        );
    }
    let id = Id::new();
    db.execute(
        "INSERT INTO test_suites (id, api_id, name) VALUES (?, ?, ?)",
        params![id, api.id, name],
    )?;
    add_test_cases(db, id, cases)
}

pub fn add_test_cases(
    db: &Connection,
    suite_id: Id,
    cases: &[TestCaseSpec],
) -> Result<TestSuiteSummary> {
    let suite = get_suite(db, suite_id)?;
    add_cases(db, &suite, cases)?;
    summarize(db, suite)
}

pub fn delete_test_suite(db: &Connection, suite_id: Id) -> Result<Deleted> {
    let suite = get_suite(db, suite_id)?;
    require_idle(db, suite_id)?;
    let mut also_deleted = BTreeMap::new();
    for (kind, table) in [
        ("test_cases", "test_cases"),
        ("test_executions", "test_executions"),
        ("baselines", "test_baselines"),
    ] {
        let sql = format!("SELECT count(*) FROM {table} WHERE suite_id = ?");
        also_deleted.insert(kind, count(db, &sql, [suite_id])?);
    }
    db.execute("DELETE FROM test_suites WHERE id = ?", [suite_id])?;
    Ok(Deleted {
        id: suite.id,
        name: suite.name,
        also_deleted,
    })
}

pub fn describe_case(db: &Connection, case: TestCase) -> Result<TestCaseDetails> {
    let suite = get_suite(db, case.suite_id)?;
    let assertions = case.assertions(db)?;
    let mut steps = Vec::new();
    for step in case.steps(db)? {
        steps.push(StepSpec {
            assertions: assertions
                .iter()
                .filter(|assertion| assertion.test_step_id == Some(step.id))
                .cloned()
                .map(
                    |Assertion {
                         field,
                         operator,
                         expected_value,
                         ..
                     }| AssertionSpec {
                        field,
                        operator,
                        expected: expected_value,
                    },
                )
                .collect(),
            name: step.name,
            endpoint_id: step.endpoint_id,
            request: serde_json::from_value(step.request_config)?,
            extract: step
                .extract_variables
                .as_object()
                .cloned()
                .unwrap_or_default(),
            timeout_ms: step.timeout_ms,
        });
    }

    let mut requires_variables = required_variables(&steps);
    for other in suite.test_cases(db)? {
        if other.phase == Phase::Setup && other.is_enabled && other.id != case.id {
            for step in other.steps(db)? {
                requires_variables.retain(|name| step.extract_variables.get(name).is_none());
            }
        }
    }
    Ok(TestCaseDetails {
        case: TestCaseBody {
            api_id: suite.api_id,
            name: case.name,
            description: case.description,
            test_type: case.test_type,
            priority: case.priority,
            phase: case.phase,
            steps,
        },
        test_case_id: case.id,
        suite_id: case.suite_id,
        is_enabled: case.is_enabled,
        requires_variables,
    })
}

pub struct CaseChanges {
    pub name: Option<String>,
    pub description: Option<String>,
    pub test_type: Option<TestType>,
    pub priority: Option<Level>,
    pub phase: Option<Phase>,
    pub is_enabled: Option<bool>,
    pub steps: Option<Vec<StepSpec>>,
}

pub fn update_test_case(
    db: &Connection,
    test_case_id: Id,
    changes: CaseChanges,
) -> Result<TestCaseDetails> {
    let case = get_case(db, test_case_id)?;
    let CaseChanges {
        name,
        description,
        test_type,
        priority,
        phase,
        is_enabled,
        steps,
    } = changes;
    let columns_change = name.is_some()
        || description.is_some()
        || test_type.is_some()
        || priority.is_some()
        || phase.is_some()
        || is_enabled.is_some();
    if !columns_change && steps.is_none() {
        bail!("Nothing to change was given");
    }
    db.execute(
        "UPDATE test_cases SET name = ?, description = ?, test_type = ?, priority = ?, phase = ?,
         is_enabled = ? WHERE id = ?",
        params![
            name.map(|name| require_name(&name))
                .transpose()?
                .unwrap_or(case.name),
            description.or(case.description),
            test_type.unwrap_or(case.test_type),
            priority.unwrap_or(case.priority),
            phase.unwrap_or(case.phase),
            is_enabled.unwrap_or(case.is_enabled),
            case.id
        ],
    )?;
    if let Some(steps) = steps {
        require_idle(db, case.suite_id)?;
        let suite = get_suite(db, case.suite_id)?;
        check_endpoints(db, &get_api(db, suite.api_id)?, &steps)?;
        set_steps(db, case.id, &steps)?;
    }
    describe_case(db, get_case(db, test_case_id)?)
}

pub fn list_test_suites(db: &Connection, api_id: Id) -> Result<Vec<TestSuiteSummary>> {
    get_api(db, api_id)?;
    let suites: Vec<TestSuite> = select(db, "WHERE api_id = ? ORDER BY name", [api_id])?;
    suites
        .into_iter()
        .map(|suite| summarize(db, suite))
        .collect()
}

fn summarize(db: &Connection, suite: TestSuite) -> Result<TestSuiteSummary> {
    let mut test_types = IndexMap::new();
    let mut test_cases = Vec::new();
    for case in suite.test_cases(db)? {
        *test_types.entry(case.test_type).or_default() += 1;
        test_cases.push(TestCaseSummary {
            step_count: case.steps(db)?.len(),
            test_case_id: case.id,
            name: case.name,
            test_type: case.test_type,
            priority: case.priority,
            phase: case.phase,
            is_enabled: case.is_enabled,
        });
    }
    let baselines = suite
        .baselines(db)?
        .into_iter()
        .map(|baseline| BaselineSummary {
            baseline_id: baseline.id,
            name: baseline.name,
            execution_id: baseline.execution_id,
            created_at: baseline.created_at,
        });
    Ok(TestSuiteSummary {
        suite_id: suite.id,
        api_id: suite.api_id,
        baselines: baselines.collect(),
        name: suite.name,
        description: suite.description,
        test_case_count: test_cases.len(),
        step_count: test_cases.iter().map(|case| case.step_count).sum(),
        test_types,
        test_cases,
        created_at: suite.created_at,
    })
}
