"""Tools for running saved tests."""

from __future__ import annotations

import uuid
from typing import Annotated

from fastmcp import FastMCP
from pydantic import Field

from ..db import get_session
from ..schemas import TestRunResult
from ..services.runs import results, runner, service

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
        run.execution_id, run.api_id, run.environment_id, run.cases, wait_seconds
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
    """Run a suite's enabled test cases one after another. These send real
    requests, which may create or delete data."""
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
    """Stop a running execution. A request already sent is allowed to finish."""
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


def register(mcp: FastMCP) -> None:
    sends = {"readOnlyHint": False, "destructiveHint": True, "openWorldHint": True}
    for tool in (run_test_suite, run_test_case, run_test_scenario, rerun_failed_tests):
        mcp.tool(tool, annotations=sends)
    mcp.tool(
        stop_test_execution,
        annotations={"destructiveHint": False, "idempotentHint": True},
    )
    mcp.tool(get_test_results, annotations={"readOnlyHint": True, "openWorldHint": False})
