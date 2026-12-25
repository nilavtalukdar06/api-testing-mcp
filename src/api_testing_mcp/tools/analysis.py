"""Tools for failure analysis and regression testing."""

from __future__ import annotations

import uuid
from typing import Annotated, Literal

from fastmcp import FastMCP
from pydantic import Field

from ..db import get_session
from ..schemas import (
    BaselineCreated,
    Deleted,
    FailureAnalysis,
    FailureDetails,
    RegressionReport,
    TestReport,
)
from ..services.analysis import failures, regressions, reports

ExecutionId = Annotated[uuid.UUID, Field(description="ID of a test execution")]


def analyze_failure(execution_id: ExecutionId) -> FailureAnalysis:
    """Group a test run's failures by probable cause, separating likely API
    defects from test setup problems, with a next step for each."""
    with get_session() as session:
        return failures.analyze(session, execution_id)


def get_failure_details(
    test_case_id: Annotated[uuid.UUID, Field(description="ID of a test case")],
) -> FailureDetails:
    """Get a test case's latest failure: full requests, responses, assertions
    and its recent pass/fail history."""
    with get_session() as session:
        return failures.failure_details(session, test_case_id)


def create_baseline(
    suite_id: Annotated[uuid.UUID, Field(description="ID of a test suite")],
    execution_id: ExecutionId,
    name: Annotated[str | None, Field(description="Label for the baseline")] = None,
) -> BaselineCreated:
    """Save the passing results of a suite run as known-good."""
    with get_session() as session:
        return regressions.create_baseline(session, suite_id, execution_id, name)


def delete_baseline(
    baseline_id: Annotated[uuid.UUID, Field(description="ID of a baseline")],
) -> Deleted:
    """Permanently delete a baseline. The execution it came from is kept."""
    with get_session() as session:
        return regressions.delete_baseline(session, baseline_id)


def detect_regressions(
    current_execution_id: ExecutionId,
    baseline_id: Annotated[
        uuid.UUID, Field(description="ID from create_baseline or list_test_suites")
    ],
) -> RegressionReport:
    """Find changed status codes, changed response structure and cases that
    passed in the baseline but fail now. Changed values alone are not reported."""
    with get_session() as session:
        return regressions.detect_regressions(session, current_execution_id, baseline_id)


def generate_test_report(
    execution_id: ExecutionId,
    format: Annotated[
        Literal["markdown", "junit", "json"], Field(description="Report format")
    ] = "markdown",
) -> TestReport:
    """Write a report of a test run to a file and return it. Regressions are
    included if detect_regressions has been run for it."""
    with get_session() as session:
        return reports.generate_report(session, execution_id, format)


def register(mcp: FastMCP) -> None:
    read_only = {"readOnlyHint": True, "openWorldHint": False}
    writes = {"destructiveHint": False, "openWorldHint": False}
    mcp.tool(analyze_failure, annotations=read_only)
    mcp.tool(get_failure_details, annotations=read_only)
    mcp.tool(create_baseline, annotations=writes)
    mcp.tool(detect_regressions, annotations={**writes, "idempotentHint": True})
    mcp.tool(generate_test_report, annotations={**writes, "idempotentHint": True})
    mcp.tool(delete_baseline, annotations={"destructiveHint": True, "openWorldHint": False})
