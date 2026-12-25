"""Tools for exporting suites and results."""

from __future__ import annotations

import uuid
from typing import Annotated, Literal

from fastmcp import FastMCP
from pydantic import Field

from ..db import get_session
from ..schemas import PostmanExport, ResultsExport, TestSummary
from ..services.export import postman, results, summary

ExecutionId = Annotated[uuid.UUID, Field(description="ID of a test execution")]


def export_postman_collection(
    suite_id: Annotated[uuid.UUID, Field(description="Suite ID from list_test_suites")],
) -> PostmanExport:
    """Export a suite as a Postman v2.1 collection, with its assertions as
    Postman tests. Secrets are left as empty variables."""
    with get_session() as session:
        return postman.export_collection(session, suite_id)


def export_test_results(
    execution_id: ExecutionId,
    format: Annotated[Literal["json", "junit"], Field(description="File format")],
) -> ResultsExport:
    """Export a run's results to a file: JSON with every request, response and
    assertion, or JUnit XML for CI."""
    with get_session() as session:
        return results.export_results(session, execution_id, format)


def get_test_summary(execution_id: ExecutionId) -> TestSummary:
    """Get a run's pass/fail counts, pass rate and response times."""
    with get_session() as session:
        return summary.summarize(session, execution_id)


def register(mcp: FastMCP) -> None:
    writes = {"destructiveHint": False, "idempotentHint": True, "openWorldHint": False}
    mcp.tool(export_postman_collection, annotations=writes)
    mcp.tool(export_test_results, annotations=writes)
    mcp.tool(get_test_summary, annotations={"readOnlyHint": True, "openWorldHint": False})
