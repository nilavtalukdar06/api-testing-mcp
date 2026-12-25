use super::registry::Registry;
use super::{adds, read_only};
use crate::db::{read, write};
use crate::models::Id;
use crate::services::export::results::ExportFormat;
use crate::services::export::{postman, results, summary};

arguments! {
    struct OneSuite {
        #[schemars(description = "Suite ID from list_test_suites")]
        suite_id: Id,
    }

    struct ExportResults {
        #[schemars(description = "ID of a test execution")]
        execution_id: Id,
        #[schemars(description = "File format")]
        format: ExportFormat,
    }

    struct OneExecution {
        #[schemars(description = "ID of a test execution")]
        execution_id: Id,
    }
}

pub fn register(tools: &mut Registry) {
    tools.tool(
        "export_postman_collection",
        "Export a suite as a Postman v2.1 collection, with its assertions as Postman tests. \
         Secrets are left as empty variables.",
        adds().idempotent(true),
        |OneSuite { suite_id }| read(|db| postman::export_collection(db, suite_id)),
    );
    tools.tool(
        "export_test_results",
        "Export a run's results to a file: JSON with every request, response and assertion, or \
         JUnit XML for CI.",
        adds().idempotent(true),
        |ExportResults {
             execution_id,
             format,
         }| { write(|db| results::export_results(db, execution_id, format)) },
    );
    tools.tool(
        "get_test_summary",
        "Get a run's pass/fail counts, pass rate and response times.",
        read_only(),
        |OneExecution { execution_id }| read(|db| summary::summarize(db, execution_id)),
    );
}
