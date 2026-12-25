from __future__ import annotations

import uuid
from datetime import datetime

from pydantic import BaseModel

from .environment import EnvironmentInfo


class Deleted(BaseModel):
    id: uuid.UUID
    name: str
    also_deleted: dict[str, int]
    """What went with it, by kind."""


class EnvironmentUpdated(EnvironmentInfo):
    secrets_removed: bool


class TestExecutionSummary(BaseModel):
    execution_id: uuid.UUID
    suite_id: uuid.UUID
    suite_name: str
    environment: str
    status: str
    total: int
    passed: int
    failed: int
    started_at: datetime | None
    is_baseline: bool


class HistoryCleared(BaseModel):
    test_executions: int
    request_executions: int
    report_files: int
    kept_for_baselines: int
    """Old runs left in place because a baseline is built on them."""


class PartlyTested(BaseModel):
    endpoint: str
    test_cases: int
    missing_test_types: list[str]


class CoverageReport(BaseModel):
    api_id: uuid.UUID
    endpoints: int
    tested: int
    coverage_percent: float
    untested: list[str]
    partly_tested: list[PartlyTested]
    fully_tested: list[str]
    """Endpoints with every test type that applies to them."""
    not_in_spec: list[str]
    """Requests in saved tests that match nothing in the latest spec."""
    not_shown: int
    """Entries left out because a list was too long."""
