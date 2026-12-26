use std::cmp::Reverse;
use std::hash::Hash;

use indexmap::IndexMap;
use rusqlite::Connection;

use crate::compat::round1;
use crate::error::Result;
use crate::models::{Id, Phase, StepStatus, TestCase};
use crate::schemas::{Counts, ResponseTimes, SlowRequest, TestSummary};
use crate::services::analysis::regressions::stored_regressions;
use crate::services::runs::results::{
    CaseRun, CaseStatus, case_runs, environment_of, get_execution,
};
use crate::services::suites::get_suite;

const SLOWEST: usize = 5;

fn counts(results: impl IntoIterator<Item = Option<bool>>) -> Counts {
    let mut counts = Counts {
        total: 0,
        passed: 0,
        failed: 0,
        skipped: 0,
    };
    for result in results {
        counts.total += 1;
        *match result {
            Some(true) => &mut counts.passed,
            Some(false) => &mut counts.failed,
            None => &mut counts.skipped,
        } += 1;
    }
    counts
}

fn grouped<K: Hash + Eq>(
    cases: &[CaseRun],
    property: impl Fn(&TestCase) -> K,
) -> IndexMap<K, Counts> {
    let mut groups: IndexMap<K, Vec<Option<bool>>> = IndexMap::new();
    for run in cases.iter().filter(|run| run.case.phase == Phase::Test) {
        groups
            .entry(property(&run.case))
            .or_default()
            .push(match run.status {
                CaseStatus::Passed => Some(true),
                CaseStatus::Failed => Some(false),
                CaseStatus::Incomplete => None,
            });
    }
    groups
        .into_iter()
        .map(|(key, results)| (key, counts(results)))
        .collect()
}

pub fn summarize(db: &Connection, execution_id: Id) -> Result<TestSummary> {
    let execution = get_execution(db, execution_id)?;
    let cases = case_runs(db, &execution)?;
    let steps = || {
        cases
            .iter()
            .flat_map(|run| run.steps.iter().map(move |step| (run, step)))
    };

    let mut slowest: Vec<_> = steps()
        .filter_map(|(run, step)| {
            Some(SlowRequest {
                test_case: run.case.name.clone(),
                step: step.step.name.clone(),
                duration_ms: step.result.duration_ms?,
            })
        })
        .collect();
    slowest.sort_by_key(|request| Reverse(request.duration_ms));
    let response_times = slowest.first().map(|longest| {
        let number = slowest.len();
        let total: i64 = slowest.iter().map(|request| request.duration_ms).sum();
        let rank = (number as f64 * 0.95).ceil() as usize;
        ResponseTimes {
            average_ms: (total as f64 / number as f64).round_ties_even() as i64,
            p95_ms: slowest[number - rank].duration_ms,
            max_ms: longest.duration_ms,
        }
    });
    slowest.truncate(SLOWEST);

    let finished = execution.passed_tests + execution.failed_tests;
    let elapsed = execution
        .started_at
        .zip(execution.completed_at)
        .map(|(started, completed)| {
            let elapsed = completed.0 - started.0;
            (elapsed.num_microseconds().unwrap_or_default() as f64 / 1000.0).round_ties_even()
                as i64
        });
    let mut regressions = IndexMap::new();
    for regression in stored_regressions(db, execution.id)? {
        *regressions.entry(regression.severity).or_default() += 1;
    }

    Ok(TestSummary {
        execution_id: execution.id,
        suite_name: get_suite(db, execution.suite_id)?.name,
        environment: environment_of(db, &execution)?.name,
        status: execution.status,
        test_cases: Counts {
            total: execution.total_tests,
            passed: execution.passed_tests,
            failed: execution.failed_tests,
            skipped: execution.total_tests - finished,
        },
        pass_rate: match finished {
            0 => 0.0,
            finished => round1((100 * execution.passed_tests) as f64 / finished as f64),
        },
        steps: counts(steps().map(|(_, step)| match step.result.status {
            StepStatus::Passed => Some(true),
            StepStatus::Failed => Some(false),
            StepStatus::Skipped => None,
        })),
        assertions: counts(
            steps().flat_map(|(_, step)| step.checks.iter().map(|check| Some(check.passed))),
        ),
        by_test_type: grouped(&cases, |case| case.test_type),
        by_priority: grouped(&cases, |case| case.priority),
        duration_ms: elapsed,
        response_times,
        slowest_requests: slowest,
        regressions,
        started_at: execution.started_at,
        completed_at: execution.completed_at,
    })
}
