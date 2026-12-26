use rmcp::model::ToolAnnotations;

use super::registry::Registry;
use super::{destroys, read_only, sends};
use crate::db::{read, write};
use crate::error::Result;
use crate::models::Id;
use crate::schemas::TestRunResult;
use crate::services::history;
use crate::services::runs::{results, runner, service};

arguments! {
    struct RunSuite {
        #[schemars(description = "Suite ID from list_test_suites")]
        suite_id: Id,
        #[schemars(description = "Environment to run against; default is the active one")]
        environment_id: Option<Id>,
        #[schemars(description = "How long to wait before returning while the run continues")]
        #[serde(default = "thirty")]
        #[schemars(range(min = 0, max = 300))]
        wait_seconds: f64,
    }

    struct RunCase {
        #[schemars(description = "Test case ID from list_test_suites")]
        test_case_id: Id,
        #[schemars(description = "How long to wait before returning while the run continues")]
        #[serde(default = "thirty")]
        #[schemars(range(min = 0, max = 300))]
        wait_seconds: f64,
    }

    struct RunScenario {
        #[schemars(description = "Test case ID of a multi-step workflow")]
        scenario_id: Id,
        #[schemars(description = "How long to wait before returning while the run continues")]
        #[serde(default = "thirty")]
        #[schemars(range(min = 0, max = 300))]
        wait_seconds: f64,
    }

    struct Rerun {
        #[schemars(description = "ID of a test execution")]
        execution_id: Id,
        #[schemars(description = "How long to wait before returning while the run continues")]
        #[serde(default = "thirty")]
        #[schemars(range(min = 0, max = 300))]
        wait_seconds: f64,
    }

    struct OneExecution {
        #[schemars(description = "ID of a test execution")]
        execution_id: Id,
    }

    struct ListExecutions {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        #[schemars(description = "Only this suite")]
        suite_id: Option<Id>,
        #[serde(default = "twenty")]
        #[schemars(range(min = 1, max = 100))]
        limit: i64,
    }

    struct ClearHistory {
        #[schemars(description = "0 deletes all finished history")]
        #[schemars(range(min = 0))]
        older_than_days: u64,
        #[schemars(description = "Only this API; default is every API")]
        api_id: Option<Id>,
    }
}

fn thirty() -> f64 {
    30.0
}

fn twenty() -> i64 {
    20
}

fn describe(execution_id: Id) -> Result<TestRunResult> {
    read(|db| results::describe_run(db, execution_id))
}

fn start(run: service::Run, wait_seconds: f64) -> Result<TestRunResult> {
    let execution_id = run.target.execution_id;
    runner::start(run.target, run.plan, wait_seconds);
    describe(execution_id)
}

pub fn register(tools: &mut Registry) {
    tools.tool(
        "run_test_suite",
        "Run a suite's enabled test cases one after another, with its setup cases first and \
         cleanup cases last. These send real requests, which may create or delete data.",
        sends(),
        |RunSuite {
             suite_id,
             environment_id,
             wait_seconds,
         }| {
            let run = write(|db| service::plan_suite_run(db, suite_id, environment_id))?;
            start(run, wait_seconds)
        },
    );
    tools.tool(
        "run_test_case",
        "Run one test case against the active environment.",
        sends(),
        |RunCase {
             test_case_id,
             wait_seconds,
         }| {
            start(
                write(|db| service::plan_case_run(db, test_case_id))?,
                wait_seconds,
            )
        },
    );
    tools.tool(
        "run_test_scenario",
        "Run a workflow: steps in order, passing extracted values along. A failed step skips the \
         rest.",
        sends(),
        |RunScenario {
             scenario_id,
             wait_seconds,
         }| {
            start(
                write(|db| service::plan_case_run(db, scenario_id))?,
                wait_seconds,
            )
        },
    );
    tools.tool(
        "rerun_failed_tests",
        "Run the failed test cases of an execution again, as a new execution.",
        sends(),
        |Rerun {
             execution_id,
             wait_seconds,
         }| {
            start(
                write(|db| service::plan_rerun(db, execution_id))?,
                wait_seconds,
            )
        },
    );
    tools.tool(
        "stop_test_execution",
        "Stop a running execution. A request already sent is allowed to finish, and the suite's \
         cleanup cases still run.",
        ToolAnnotations::new().destructive(false).idempotent(true),
        |OneExecution { execution_id }| {
            read(|db| results::get_execution(db, execution_id))?;
            runner::stop(execution_id)?;
            describe(execution_id)
        },
    );
    tools.tool(
        "get_test_results",
        "Get an execution's status and results, with details of failures.",
        read_only(),
        |OneExecution { execution_id }| describe(execution_id),
    );
    tools.list_tool(
        "list_test_executions",
        "List an API's test executions, newest first.",
        read_only(),
        |ListExecutions {
             api_id,
             suite_id,
             limit,
         }| { read(|db| history::list_test_executions(db, api_id, suite_id, limit)) },
    );
    tools.tool(
        "clear_history",
        "Permanently delete old test executions, single request executions and report files. \
         Suites, and runs that baselines are built on, are kept.",
        destroys(),
        |ClearHistory {
             older_than_days,
             api_id,
         }| { write(|db| history::clear_history(db, older_than_days, api_id)) },
    );
}
