"""Tools for checking whether an API behaved correctly."""

from __future__ import annotations

import uuid
from typing import Annotated, Any

from fastmcp import FastMCP
from pydantic import Field

from ..db import get_session
from ..schemas import (
    AssertionReport,
    AssertionResultInfo,
    AssertionSpec,
    ComparisonResult,
    ContractResult,
    SchemaError,
    SchemaValidationResult,
)
from ..services.checks.compare import compare
from ..services.checks.contract import validate_contract
from ..services.checks.json_schema import check_user_schema, validation_errors
from ..services.checks.responses import load_response
from ..services.runs.assertions import evaluate
from .apis import ApiId

ExecutionId = Annotated[
    uuid.UUID, Field(description="execution_id returned by execute_request")
]


def validate_response_schema(
    execution_id: ExecutionId,
    schema: Annotated[dict[str, Any], Field(description="JSON Schema for the body")],
) -> SchemaValidationResult:
    """Validate a response body against a JSON Schema. `$ref`s to URLs are not
    fetched."""
    validator = check_user_schema(schema)
    with get_session() as session:
        response = load_response(session, execution_id)
        try:
            body = response.require_json()
        except ValueError:
            error = SchemaError(location="body", message="Not JSON", rule="json")
            return SchemaValidationResult(valid=False, error_count=1, errors=[error])
        count, errors = validation_errors(validator, body, response.show)
    return SchemaValidationResult(
        valid=not count,
        error_count=count,
        errors=[
            SchemaError(location=location, message=message, rule=rule)
            for location, message, rule in errors
        ],
    )


def assert_response(
    execution_id: ExecutionId,
    assertions: Annotated[list[AssertionSpec], Field(min_length=1, max_length=100)],
) -> AssertionReport:
    """Check a response against assertions on its status, headers, body and
    duration."""
    with get_session() as session:
        response = load_response(session, execution_id)
    results = []
    for assertion in assertions:
        verdict = evaluate(
            assertion.field, assertion.operator, assertion.expected, response.outcome
        )
        results.append(
            AssertionResultInfo(
                field=assertion.field,
                operator=assertion.operator,
                expected=assertion.expected,
                actual=response.show(verdict.actual),
                passed=verdict.passed,
                message=response.show(verdict.message),
            )
        )
    failed = sum(not result.passed for result in results)
    return AssertionReport(
        passed=not failed, total=len(results), failed=failed, results=results
    )


def compare_responses(
    execution_id_1: ExecutionId,
    execution_id_2: ExecutionId,
    ignore: Annotated[
        list[str] | None,
        Field(
            description=(
                "Paths expected to differ, e.g. body.created_at, "
                "body.items[*].id, headers.server or status"
            )
        ),
    ] = None,
) -> ComparisonResult:
    """Compare the status, headers and body of two responses. Headers that
    normally vary, such as date, are left out."""
    with get_session() as session:
        first = load_response(session, execution_id_1)
        second = load_response(session, execution_id_2)
    return compare(first, second, ignore or [])


def validate_api_contract(api_id: ApiId, execution_id: ExecutionId) -> ContractResult:
    """Check a response's status, content type and body against the API's
    discovered OpenAPI/Swagger document."""
    with get_session() as session:
        return validate_contract(session, api_id, execution_id)


def register(mcp: FastMCP) -> None:
    read_only = {"readOnlyHint": True, "openWorldHint": False}
    for tool in (
        validate_response_schema,
        assert_response,
        compare_responses,
        validate_api_contract,
    ):
        mcp.tool(tool, annotations=read_only)
