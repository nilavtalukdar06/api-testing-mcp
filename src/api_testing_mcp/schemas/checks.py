from __future__ import annotations

from typing import Any, Literal

from pydantic import BaseModel


class SchemaError(BaseModel):
    location: str
    """Where in the response body, e.g. body.items[0].id"""
    message: str
    rule: str
    """The JSON Schema keyword that failed."""


class SchemaValidationResult(BaseModel):
    valid: bool
    error_count: int
    errors: list[SchemaError]


class AssertionResultInfo(BaseModel):
    field: str
    operator: str
    expected: Any
    actual: Any
    passed: bool
    message: str | None


class AssertionReport(BaseModel):
    passed: bool
    total: int
    failed: int
    results: list[AssertionResultInfo]


class Difference(BaseModel):
    path: str
    change: Literal["added", "removed", "changed", "type_changed"]
    before: Any
    after: Any


class ComparisonResult(BaseModel):
    identical: bool
    """Same status, headers and body, leaving aside ignored and volatile ones."""
    status_codes: list[int]
    duration_ms: list[int | None]
    header_differences: list[Difference]
    body_differences: list[Difference]
    body_difference_count: int
    truncated_bodies: bool
    """A body was cut off when stored, so only the stored part was compared."""


class Violation(BaseModel):
    location: str
    message: str
    rule: str


class ContractResult(BaseModel):
    valid: bool
    endpoint: str | None
    """The spec operation the request matched."""
    status_code: int
    violations: list[Violation]
    violation_count: int
    warnings: list[str]
