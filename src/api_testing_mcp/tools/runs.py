"""Tools for running saved tests."""

from __future__ import annotations

import uuid
from typing import Annotated

from fastmcp import FastMCP
from pydantic import Field

from ..db import get_session
from ..schemas import HistoryCleared, TestExecutionSummary, TestRunResult
from ..services import history
from ..services.runs import results, runner, service
from .apis import ApiId

ExecutionId = Annotated[uuid.UUID, Field(description="ID of a test execution")]
TestCaseId = Annotated[
    uuid.UUID, Field(description="Test case ID from list_test_suites")
]
WaitSeconds = Annotated[
    float,
    Field(
        ge=0,
        le=300,
        description="How long to wait before returning while the run continues",
    ),
]


def _results(execution_id: uuid.UUID) -> TestRunResult:
    with get_session() as session:
        return results.describe_run(session, execution_id)


def _start(run: service.Run, wait_seconds: float) -> TestRunResult:
    runner.start(
        run.execution_id, run.api_id, run.environment_id, run.plan, wait_seconds
    )
    return _results(run.execution_id)


def run_test_suite(
    suite_id: Annotated[uuid.UUID, Field(description="Suite ID from list_test_suites")],
    environment_id: Annotated[
        uuid.UUID | None,
        Field(description="Environment to run against; default is the active one"),
    ] = None,
    wait_seconds: WaitSeconds = 30,
) -> TestRunResult:
    """Run a suite's enabled test cases one after another, with its setup
    cases first and cleanup cases last. These send real requests, which may
    create or delete data."""
    with get_session() as session:
        run = service.plan_suite_run(session, suite_id, environment_id)
    return _start(run, wait_seconds)


def run_test_case(
    test_case_id: TestCaseId, wait_seconds: WaitSeconds = 30
) -> TestRunResult:
    """Run one test case against the active environment."""
    with get_session() as session:
        run = service.plan_case_run(session, test_case_id)
    return _start(run, wait_seconds)


def run_test_scenario(
    scenario_id: Annotated[
        uuid.UUID, Field(description="Test case ID of a multi-step workflow")
    ],
    wait_seconds: WaitSeconds = 30,
) -> TestRunResult:
    """Run a workflow: steps in order, passing extracted values along. A failed
    step skips the rest."""
    with get_session() as session:
        run = service.plan_case_run(session, scenario_id)
    return _start(run, wait_seconds)


def stop_test_execution(execution_id: ExecutionId) -> TestRunResult:
    """Stop a running execution. A request already sent is allowed to finish,
    and the suite's cleanup cases still run."""
    with get_session() as session:
        results.get_execution(session, execution_id)
    runner.stop(execution_id)
    return _results(execution_id)


def get_test_results(execution_id: ExecutionId) -> TestRunResult:
    """Get an execution's status and results, with details of failures."""
    return _results(execution_id)


def rerun_failed_tests(
    execution_id: ExecutionId, wait_seconds: WaitSeconds = 30
) -> TestRunResult:
    """Run the failed test cases of an execution again, as a new execution."""
    with get_session() as session:
        run = service.plan_rerun(session, execution_id)
    return _start(run, wait_seconds)


def list_test_executions(
    api_id: ApiId,
    suite_id: Annotated[uuid.UUID | None, Field(description="Only this suite")] = None,
    limit: Annotated[int, Field(ge=1, le=100)] = 20,
) -> list[TestExecutionSummary]:
    """List an API's test executions, newest first."""
    with get_session() as session:
        return history.list_test_executions(session, api_id, suite_id, limit)


def clear_history(
    older_than_days: Annotated[
        int, Field(ge=0, description="0 deletes all finished history")
    ],
    api_id: Annotated[
        uuid.UUID | None, Field(description="Only this API; default is every API")
    ] = None,
) -> HistoryCleared:
    """Permanently delete old test executions, single request executions and
    report files. Suites, and runs that baselines are built on, are kept."""
    with get_session() as session:
        return history.clear_history(session, older_than_days, api_id)


def register(mcp: FastMCP) -> None:
    sends = {"readOnlyHint": False, "destructiveHint": True, "openWorldHint": True}
    for tool in (run_test_suite, run_test_case, run_test_scenario, rerun_failed_tests):
        mcp.tool(tool, annotations=sends)
    mcp.tool(
        stop_test_execution,
        annotations={"destructiveHint": False, "idempotentHint": True},
    )
    mcp.tool(get_test_results, annotations={"readOnlyHint": True, "openWorldHint": False})
    mcp.tool(
        list_test_executions,
        annotations={"readOnlyHint": True, "openWorldHint": False},
    )
    mcp.tool(clear_history, annotations={"destructiveHint": True, "openWorldHint": False})
