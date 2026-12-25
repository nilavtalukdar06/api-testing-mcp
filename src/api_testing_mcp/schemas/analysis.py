from __future__ import annotations

import uuid
from datetime import datetime
from typing import Any, Literal

from pydantic import BaseModel

Severity = Literal["low", "medium", "high", "critical"]


class FailedCaseRef(BaseModel):
    test_case_id: uuid.UUID
    name: str
    endpoint: str | None
    status_code: int | None
    evidence: str


class FailureCategory(BaseModel):
    category: str
    severity: Severity
    likely_api_defect: bool
    """False when the test setup is the more probable cause."""
    count: int
    explanation: str
    next_step: str
    cases: list[FailedCaseRef]


class FailureAnalysis(BaseModel):
    execution_id: uuid.UUID
    status: str
    total: int
    passed: int
    failed: int
    not_run: int
    summary: str
    categories: list[FailureCategory]
    """Likely API defects first, most severe first."""


class AssertionDetail(BaseModel):
    field: str
    operator: str
    expected: Any
    actual: Any
    passed: bool
    message: str | None


class StepDetail(BaseModel):
    name: str
    status: str
    status_code: int | None
    duration_ms: int | None
    error: str | None
    request: dict[str, Any] | None
    response: dict[str, Any] | None
    assertions: list[AssertionDetail]


class HistoryEntry(BaseModel):
    execution_id: uuid.UUID
    status: str
    started_at: datetime | None


class FailureDetails(BaseModel):
    test_case_id: uuid.UUID
    name: str
    test_type: str
    priority: str
    description: str | None
    latest_status: str
    execution_id: uuid.UUID
    """The most recent execution in which the case failed."""
    category: str
    likely_api_defect: bool
    explanation: str
    next_step: str
    steps: list[StepDetail]
    history: list[HistoryEntry]
    """Newest first. A mix of passes and failures suggests a flaky test."""


class BaselineSummary(BaseModel):
    baseline_id: uuid.UUID
    name: str
    execution_id: uuid.UUID
    created_at: datetime


class BaselineCreated(BaselineSummary):
    suite_id: uuid.UUID
    case_count: int
    excluded: list[str]
    """Cases left out because they did not pass."""


class Regression(BaseModel):
    test_case_id: uuid.UUID
    name: str
    step: str
    type: Literal["status_change", "schema_change", "behavior_change"]
    severity: Severity
    detail: str
    expected: dict[str, Any]
    actual: dict[str, Any]


class RegressionReport(BaseModel):
    baseline_id: uuid.UUID
    execution_id: uuid.UUID
    regressed: bool
    compared_cases: int
    regressed_cases: int
    regressions: list[Regression]
    """Most severe first."""
    not_compared: list[str]
    """Baseline cases without a result in this execution."""
    notes: list[str]


class TestReport(BaseModel):
    execution_id: uuid.UUID
    format: Literal["markdown", "junit", "json"]
    path: str
    content: str
    content_truncated: bool
    """The file at `path` is always complete."""
