from __future__ import annotations

import uuid
from datetime import datetime
from typing import Any, Literal

from pydantic import BaseModel


class AssertionFailure(BaseModel):
    field: str
    operator: str
    expected: Any
    actual: Any
    message: str | None


class StepOutcome(BaseModel):
    name: str
    status: Literal["passed", "failed", "skipped"]
    method: str | None
    url: str | None
    status_code: int | None
    duration_ms: int | None
    error: str | None
    failed_assertions: list[AssertionFailure]
    request_body: Any
    response_body: Any
    """Bodies are shown for failed steps only, shortened if long."""


class CaseResult(BaseModel):
    test_case_id: uuid.UUID
    name: str
    test_type: str
    priority: str
    phase: Literal["test", "setup", "cleanup"]
    status: Literal["passed", "failed", "incomplete"]
    steps: list[StepOutcome]
    """Empty for passed cases."""


class TestRunResult(BaseModel):
    execution_id: uuid.UUID
    suite_id: uuid.UUID
    suite_name: str
    environment: str
    status: Literal["pending", "running", "completed", "failed", "cancelled"]
    """completed means every case ran, whether or not they passed; failed means
    a setup case failed or the run itself broke off."""
    total: int
    """Counts here cover tests, not setup and cleanup cases."""
    passed: int
    failed: int
    not_run: int
    started_at: datetime | None
    completed_at: datetime | None
    test_cases: list[CaseResult]
    """Cases with results so far, failures first."""
