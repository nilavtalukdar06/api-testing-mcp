"""List past test runs and delete old history."""

from __future__ import annotations

import uuid
from datetime import UTC, datetime, timedelta
from pathlib import Path

from sqlalchemy import delete, func, select
from sqlalchemy.orm import Session

from ..models import (
    ExecutionArtifact,
    RequestExecution,
    TestBaseline,
    TestExecution,
    TestSuite,
)
from ..schemas import HistoryCleared, TestExecutionSummary
from .apis import get_api
from .export.files import REPORTS_DIR


def list_test_executions(
    session: Session, api_id: uuid.UUID, suite_id: uuid.UUID | None, limit: int
) -> list[TestExecutionSummary]:
    get_api(session, api_id)
    query = select(TestExecution).join(TestSuite).where(TestSuite.api_id == api_id)
    if suite_id is not None:
        query = query.where(TestSuite.id == suite_id)
    executions = session.scalars(
        query.order_by(
            TestExecution.created_at.desc(), TestExecution.started_at.desc()
        ).limit(limit)
    ).all()
    baselines = set(session.scalars(select(TestBaseline.execution_id)))
    return [
        TestExecutionSummary(
            execution_id=e.id,
            suite_id=e.suite_id,
            suite_name=e.suite.name,
            environment=e.environment.name,
            status=e.status,
            total=e.total_tests,
            passed=e.passed_tests,
            failed=e.failed_tests,
            started_at=e.started_at,
            is_baseline=e.id in baselines,
        )
        for e in executions
    ]


def clear_history(
    session: Session, older_than_days: int, api_id: uuid.UUID | None
) -> HistoryCleared:
    """Delete finished runs, single requests and report files. Runs that a
    baseline is built on stay."""
    cutoff = datetime.now(UTC).replace(tzinfo=None) - timedelta(days=older_than_days)
    runs = select(TestExecution.id).where(
        TestExecution.created_at < cutoff,
        TestExecution.status.not_in(("pending", "running")),
    )
    requests = delete(RequestExecution).where(RequestExecution.created_at < cutoff)
    if api_id is not None:
        get_api(session, api_id)
        runs = runs.join(TestSuite).where(TestSuite.api_id == api_id)
        requests = requests.where(RequestExecution.api_id == api_id)

    in_baseline = TestExecution.id.in_(select(TestBaseline.execution_id))
    kept = session.scalar(select(func.count()).select_from(runs.where(in_baseline).subquery()))
    old = runs.where(~in_baseline)
    paths = session.scalars(
        select(ExecutionArtifact.storage_path).where(ExecutionArtifact.execution_id.in_(old))
    ).all()
    # Database cascades remove the results that belong to each run.
    deleted_runs = session.execute(
        delete(TestExecution)
        .where(TestExecution.id.in_(old))
        .execution_options(synchronize_session=False)
    ).rowcount
    deleted_requests = session.execute(
        requests.execution_options(synchronize_session=False)
    ).rowcount

    files = 0
    for path in {Path(p) for p in paths}:
        if path.parent == REPORTS_DIR and path.is_file():
            path.unlink()
            files += 1
    return HistoryCleared(
        test_executions=deleted_runs,
        request_executions=deleted_requests,
        report_files=files,
        kept_for_baselines=kept,
    )
