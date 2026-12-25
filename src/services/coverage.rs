use std::collections::{HashMap, HashSet};

use rusqlite::Connection;

use super::apis::get_api;
use super::checks::contract::{candidate_paths, match_operation};
use super::discovery::require_spec;
use super::generation::context::{load_contexts, spec_base_path};
use super::generation::edge_cases::edge_cases;
use crate::compat::{round1, text};
use crate::db::{first, select};
use crate::error::Result;
use crate::models::{Endpoint, Id, TestCase, TestType};
use crate::schemas::{CoverageReport, PartlyTested};

const MAX_LISTED: usize = 100;

#[derive(Default)]
struct Reached {
    cases: usize,
    types: HashSet<TestType>,
}

pub fn test_coverage(db: &Connection, api_id: Id) -> Result<CoverageReport> {
    let contexts = load_contexts(db, api_id)?;
    let document = require_spec(db, api_id)?.spec_document;
    let api = get_api(db, api_id)?;
    let mut bases: Vec<_> = api
        .environments(db)?
        .into_iter()
        .map(|e| e.base_url)
        .collect();
    bases.push(api.base_url);
    let base_path = spec_base_path(&document);
    let operations = contexts.iter().map(|context| &context.operation);

    let mut reached: HashMap<String, Reached> = HashMap::new();
    let mut unknown: Vec<String> = Vec::new();
    let cases: Vec<TestCase> = select(
        db,
        "WHERE suite_id IN (SELECT id FROM test_suites WHERE api_id = ?)
         AND is_enabled AND phase = 'test' ORDER BY rowid",
        [api_id],
    )?;
    for case in cases {
        let mut labels = HashSet::new();
        for step in case.steps(db)? {
            let endpoint: Option<Endpoint> = first(db, "WHERE id = ?", [step.endpoint_id])?;
            let label = endpoint.map(|endpoint| format!("{} {}", endpoint.method, endpoint.path));
            if let Some(label) =
                label.filter(|label| operations.clone().any(|o| o.label() == *label))
            {
                labels.insert(label);
                continue;
            }
            let method = text(&step.request_config["method"]).to_uppercase();
            let written = text(&step.request_config["url"]);
            let url = match written.contains("://") {
                true => written.clone(),
                false => format!("/{}", written.trim_start_matches('/')),
            };
            let paths = candidate_paths(&url, &bases, &base_path);
            match match_operation(operations.clone(), &method, &paths) {
                Some(operation) => drop(labels.insert(operation.label())),
                None => {
                    let label = format!("{method} {written}");
                    if !unknown.contains(&label) {
                        unknown.push(label);
                    }
                }
            }
        }
        for label in labels {
            let reached = reached.entry(label).or_default();
            reached.cases += 1;
            reached.types.insert(case.test_type);
        }
    }

    let mut untested = Vec::new();
    let mut partly = Vec::new();
    let mut fully = Vec::new();
    for context in &contexts {
        let label = context.label();
        let Some(reached) = reached.get(&label) else {
            untested.push(label);
            continue;
        };
        let applies = |test_type: &TestType| match test_type {
            TestType::HappyPath => true,
            TestType::EdgeCase => !edge_cases(context).is_empty(),
            TestType::Security => context.secured,
        };
        let missing: Vec<_> = TestType::ALL
            .iter()
            .copied()
            .filter(|test_type| !reached.types.contains(test_type) && applies(test_type))
            .collect();
        if missing.is_empty() {
            fully.push(label);
        } else {
            partly.push(PartlyTested {
                endpoint: label,
                test_cases: reached.cases,
                missing_test_types: missing,
            });
        }
    }

    let tested = partly.len() + fully.len();
    let lengths = [untested.len(), partly.len(), fully.len(), unknown.len()];
    let not_shown = lengths
        .iter()
        .map(|length| length.saturating_sub(MAX_LISTED))
        .sum();
    untested.truncate(MAX_LISTED);
    partly.truncate(MAX_LISTED);
    fully.truncate(MAX_LISTED);
    unknown.truncate(MAX_LISTED);
    Ok(CoverageReport {
        api_id,
        endpoints: contexts.len(),
        tested,
        coverage_percent: match contexts.len() {
            0 => 0.0,
            count => round1((100 * tested) as f64 / count as f64),
        },
        untested,
        partly_tested: partly,
        fully_tested: fully,
        not_in_spec: unknown,
        not_shown,
    })
}
