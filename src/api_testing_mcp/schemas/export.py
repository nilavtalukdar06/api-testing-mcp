from __future__ import annotations

import uuid
from datetime import datetime
from typing import Literal

from pydantic import BaseModel


class ExportedFile(BaseModel):
    path: str
    content: str
    content_truncated: bool
    """The file at `path` is always complete."""


class PostmanExport(ExportedFile):
    suite_id: uuid.UUID
    request_count: int
    variables_to_set: list[str]
    """Left empty in the collection, including every secret."""
    notes: list[str]


class ResultsExport(ExportedFile):
    execution_id: uuid.UUID
    format: Literal["json", "junit"]


class Counts(BaseModel):
    total: int
    passed: int
    failed: int
    skipped: int


class ResponseTimes(BaseModel):
    average_ms: int
    p95_ms: int
    max_ms: int


class SlowRequest(BaseModel):
    test_case: str
    step: str
    duration_ms: int


class TestSummary(BaseModel):
    execution_id: uuid.UUID
    suite_name: str
    environment: str
    status: str
    test_cases: Counts
    """`skipped` counts cases that were not run to the end."""
    pass_rate: float
    """Percentage of the cases that finished."""
    steps: Counts
    assertions: Counts
    by_test_type: dict[str, Counts]
    by_priority: dict[str, Counts]
    duration_ms: int | None
    response_times: ResponseTimes | None
    slowest_requests: list[SlowRequest]
    regressions: dict[str, int]
    """By severity, from detect_regressions."""
    started_at: datetime | None
    completed_at: datetime | None
