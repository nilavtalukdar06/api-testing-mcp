"""Tools for generating and saving test cases."""

from __future__ import annotations

import uuid
from typing import Annotated

from fastmcp import FastMCP
from pydantic import Field

from ..db import get_session
from ..schemas import (
    CoverageReport,
    Deleted,
    GeneratedTests,
    Phase,
    Priority,
    StepSpec,
    TestCaseDetails,
    TestCaseSpec,
    TestSuiteSummary,
    TestType,
)
from ..services import coverage, suites
from ..services.generation import context as contexts
from ..services.generation import drafts
from ..services.generation.builder import happy_path_cases
from ..services.generation.edge_cases import edge_cases
from ..services.generation.security_tests import security_cases
from ..services.generation.workflows import build_workflow
from .apis import ApiId

# Keeps one result small enough for a model to read.
MAX_CASES = 60
GENERATORS = {
    "happy_path": happy_path_cases,
    "edge_case": edge_cases,
    "security": security_cases,
}
EndpointId = Annotated[
    uuid.UUID, Field(description="Endpoint ID from list_endpoints or inspect_endpoint")
]


def _generate(
    targets: list[contexts.EndpointContext], test_types: list[str]
) -> GeneratedTests:
    cases, notes = [], []
    # By type first, so the cap cannot leave some endpoints with no coverage.
    for test_type in dict.fromkeys(test_types):
        for target in targets:
            cases += GENERATORS[test_type](target)
    if "security" in test_types:
        public = [t.label for t in targets if not t.secured]
        if public:
            notes.append(
                f"No security tests for {', '.join(public)}: the spec declares no "
                "authentication there"
            )
    if len(cases) > MAX_CASES:
        notes.append(
            f"Returned {MAX_CASES} of {len(cases)} cases; ask for fewer endpoints "
            "or test types to get the rest"
        )
    cases = cases[:MAX_CASES]
    # Last, so a suite does not delete what its other tests still need.
    cases.sort(
        key=lambda c: c.test_type == "happy_path"
        and c.steps[0].request.method == "DELETE"
    )
    return GeneratedTests(
        api_id=targets[0].api_id,
        test_cases=drafts.remember(cases),
        notes=notes,
    )


def generate_test_cases(
    api_id: ApiId,
    endpoints: Annotated[
        list[str],
        Field(min_length=1, description='Endpoint IDs or "METHOD /path" strings'),
    ],
    test_types: Annotated[list[TestType], Field(min_length=1)],
) -> GeneratedTests:
    """Generate test cases for endpoints. Nothing is saved or sent; save the
    ones to keep with save_test_suite."""
    with get_session() as session:
        targets = contexts.select_contexts(
            contexts.load_contexts(session, api_id), endpoints
        )
        return _generate(targets, test_types)


def generate_edge_cases(endpoint_id: EndpointId) -> GeneratedTests:
    """Generate boundary and invalid-input test cases for one endpoint."""
    with get_session() as session:
        return _generate([contexts.load_context(session, endpoint_id)], ["edge_case"])


def generate_security_tests(endpoint_id: EndpointId) -> GeneratedTests:
    """Generate authentication and authorization test cases for one endpoint."""
    with get_session() as session:
        return _generate([contexts.load_context(session, endpoint_id)], ["security"])


def generate_workflow_tests(
    api_id: ApiId,
    workflow_description: Annotated[
        str,
        Field(
            description=(
                "Steps in order, e.g. 'log in, then create an order, then get the "
                "order'. Use 'METHOD /path' in a step for an exact endpoint."
            )
        ),
    ],
) -> GeneratedTests:
    """Generate a multi-endpoint test that passes IDs and tokens between steps.
    Matching is by keywords, so check the chosen endpoints."""
    with get_session() as session:
        case, notes = build_workflow(
            workflow_description, contexts.load_contexts(session, api_id)
        )
    return GeneratedTests(api_id=api_id, test_cases=drafts.remember([case]), notes=notes)


TestCases = Annotated[
    list[str | TestCaseSpec],
    Field(
        min_length=1,
        description="draft_id strings of generated cases, or full test cases",
    ),
]
SuiteId = Annotated[uuid.UUID, Field(description="Suite ID from list_test_suites")]
TestCaseId = Annotated[
    uuid.UUID, Field(description="Test case ID from list_test_suites")
]


def _resolve(test_cases: list[str | TestCaseSpec]) -> list[TestCaseSpec]:
    return [drafts.recall(c) if isinstance(c, str) else c for c in test_cases]


def save_test_suite(
    name: Annotated[str, Field(description="Suite name, unique for the API")],
    test_cases: TestCases,
) -> TestSuiteSummary:
    """Save test cases as a suite. All must belong to one API."""
    cases = _resolve(test_cases)
    with get_session() as session:
        return suites.save_test_suite(session, name, cases)


def list_test_suites(api_id: ApiId) -> list[TestSuiteSummary]:
    """List an API's saved test suites."""
    with get_session() as session:
        return suites.list_test_suites(session, api_id)


def add_test_cases(suite_id: SuiteId, test_cases: TestCases) -> TestSuiteSummary:
    """Add test cases to the end of an existing suite."""
    cases = _resolve(test_cases)
    with get_session() as session:
        return suites.add_test_cases(session, suite_id, cases)


def get_test_case(test_case_id: TestCaseId) -> TestCaseDetails:
    """Get a saved test case with its requests, assertions and extractions."""
    with get_session() as session:
        return suites.describe_case(suites.get_case(session, test_case_id))


def update_test_case(
    test_case_id: TestCaseId,
    name: str | None = None,
    description: str | None = None,
    test_type: TestType | None = None,
    priority: Priority | None = None,
    phase: Phase | None = None,
    is_enabled: Annotated[
        bool | None, Field(description="False leaves the case out of suite runs")
    ] = None,
    steps: Annotated[
        list[StepSpec] | None,
        Field(
            min_length=1,
            description="Replaces all steps; start from those get_test_case returns",
        ),
    ] = None,
) -> TestCaseDetails:
    """Change a saved test case. Omitted fields stay as they are. Past results
    of removed steps and assertions are deleted."""
    changes = {
        "name": name,
        "description": description,
        "test_type": test_type,
        "priority": priority,
        "phase": phase,
        "is_enabled": is_enabled,
    }
    with get_session() as session:
        return suites.update_test_case(session, test_case_id, changes, steps)


def delete_test_suite(suite_id: SuiteId) -> Deleted:
    """Permanently delete a suite with its test cases, executions and
    baselines."""
    with get_session() as session:
        return suites.delete_test_suite(session, suite_id)


def get_test_coverage(api_id: ApiId) -> CoverageReport:
    """Show which endpoints have saved tests, which have none, and which test
    types are missing."""
    with get_session() as session:
        return coverage.test_coverage(session, api_id)


def register(mcp: FastMCP) -> None:
    generates = {"readOnlyHint": True, "openWorldHint": False}
    mcp.tool(generate_test_cases, annotations=generates)
    mcp.tool(generate_edge_cases, annotations=generates)
    mcp.tool(generate_security_tests, annotations=generates)
    mcp.tool(generate_workflow_tests, annotations=generates)
    mcp.tool(save_test_suite, annotations={"destructiveHint": False, "openWorldHint": False})
    mcp.tool(list_test_suites, annotations={"readOnlyHint": True, "openWorldHint": False})
    read_only = {"readOnlyHint": True, "openWorldHint": False}
    destructive = {"destructiveHint": True, "openWorldHint": False}
    mcp.tool(add_test_cases, annotations={"destructiveHint": False, "openWorldHint": False})
    mcp.tool(get_test_case, annotations=read_only)
    mcp.tool(update_test_case, annotations={**destructive, "idempotentHint": True})
    mcp.tool(delete_test_suite, annotations=destructive)
    mcp.tool(get_test_coverage, annotations=read_only)
