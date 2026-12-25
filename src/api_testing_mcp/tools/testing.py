"""Tools for generating and saving test cases."""

from __future__ import annotations

import uuid
from typing import Annotated

from fastmcp import FastMCP
from pydantic import Field

from ..db import get_session
from ..schemas import GeneratedTests, TestCaseSpec, TestSuiteSummary, TestType
from ..services import suites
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
    return GeneratedTests(
        api_id=targets[0].api_id,
        test_cases=drafts.remember(cases[:MAX_CASES]),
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


def save_test_suite(
    name: Annotated[str, Field(description="Suite name, unique for the API")],
    test_cases: Annotated[
        list[str | TestCaseSpec],
        Field(
            min_length=1,
            description="draft_id strings of generated cases, or full test cases",
        ),
    ],
) -> TestSuiteSummary:
    """Save test cases as a suite. All must belong to one API."""
    cases = [drafts.recall(c) if isinstance(c, str) else c for c in test_cases]
    with get_session() as session:
        return suites.save_test_suite(session, name, cases)


def list_test_suites(api_id: ApiId) -> list[TestSuiteSummary]:
    """List an API's saved test suites."""
    with get_session() as session:
        return suites.list_test_suites(session, api_id)


def register(mcp: FastMCP) -> None:
    generates = {"readOnlyHint": True, "openWorldHint": False}
    mcp.tool(generate_test_cases, annotations=generates)
    mcp.tool(generate_edge_cases, annotations=generates)
    mcp.tool(generate_security_tests, annotations=generates)
    mcp.tool(generate_workflow_tests, annotations=generates)
    mcp.tool(save_test_suite, annotations={"destructiveHint": False, "openWorldHint": False})
    mcp.tool(list_test_suites, annotations={"readOnlyHint": True, "openWorldHint": False})
