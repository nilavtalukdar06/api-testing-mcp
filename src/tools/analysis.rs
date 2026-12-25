use super::registry::Registry;
use super::{adds, destroys, read_only};
use crate::db::{read, write};
use crate::models::Id;
use crate::services::analysis::reports::ReportFormat;
use crate::services::analysis::{failures, regressions, reports};

arguments! {
    struct OneExecution {
        #[schemars(description = "ID of a test execution")]
        execution_id: Id,
    }

    struct OneCase {
        #[schemars(description = "ID of a test case")]
        test_case_id: Id,
    }

    struct CreateBaseline {
        #[schemars(description = "ID of a test suite")]
        suite_id: Id,
        #[schemars(description = "ID of a test execution")]
        execution_id: Id,
        #[schemars(description = "Label for the baseline")]
        name: Option<String>,
    }

    struct DetectRegressions {
        #[schemars(description = "ID of a test execution")]
        current_execution_id: Id,
        #[schemars(description = "ID from create_baseline or list_test_suites")]
        baseline_id: Id,
    }

    struct GenerateReport {
        #[schemars(description = "ID of a test execution")]
        execution_id: Id,
        #[schemars(description = "Report format")]
        #[serde(default)]
        format: ReportFormat,
    }

    struct OneBaseline {
        #[schemars(description = "ID of a baseline")]
        baseline_id: Id,
    }
}

pub fn register(tools: &mut Registry) {
    tools.tool(
        "analyze_failure",
        "Group a test run's failures by probable cause, separating likely API defects from test \
         setup problems, with a next step for each.",
        read_only(),
        |OneExecution { execution_id }| read(|db| failures::analyze(db, execution_id)),
    );
    tools.tool(
        "get_failure_details",
        "Get a test case's latest failure: full requests, responses, assertions and its recent \
         pass/fail history.",
        read_only(),
        |OneCase { test_case_id }| read(|db| failures::failure_details(db, test_case_id)),
    );
    tools.tool(
        "create_baseline",
        "Save the passing results of a suite run as known-good.",
        adds(),
        |CreateBaseline {
             suite_id,
             execution_id,
             name,
         }| {
            write(|db| regressions::create_baseline(db, suite_id, execution_id, name.as_deref()))
        },
    );
    tools.tool(
        "detect_regressions",
        "Find changed status codes, changed response structure and cases that passed in the \
         baseline but fail now. Changed values alone are not reported.",
        adds().idempotent(true),
        |DetectRegressions {
             current_execution_id,
             baseline_id,
         }| {
            write(|db| regressions::detect_regressions(db, current_execution_id, baseline_id))
        },
    );
    tools.tool(
        "generate_test_report",
        "Write a report of a test run to a file and return it. Regressions are included if \
         detect_regressions has been run for it.",
        adds().idempotent(true),
        |GenerateReport {
             execution_id,
             format,
         }| { write(|db| reports::generate_report(db, execution_id, format)) },
    );
    tools.tool(
        "delete_baseline",
        "Permanently delete a baseline. The execution it came from is kept.",
        destroys(),
        |OneBaseline { baseline_id }| write(|db| regressions::delete_baseline(db, baseline_id)),
    );
}
